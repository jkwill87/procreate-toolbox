use image::{GrayImage, Luma, Rgba};
use procreate::export::{ExportOptions, Format};
use procreate::testutil::{DocSpec, LayerSpec, NodeSpec, TileCodec, build, rect_layer};
use procreate::{BlendMode, CompositeOptions, Document, Node, Orientation, Rect};

const W: u32 = 300;
const H: u32 = 200;
const TS: u32 = 128;

fn red_square() -> LayerSpec {
    LayerSpec::new("Red", rect_layer(W, H, (10, 20, 50, 40), [255, 0, 0, 255]))
}

fn doc(spec: &DocSpec) -> Document {
    Document::from_bytes(build(spec)).expect("synthetic document opens")
}

fn px(doc: &Document, opts: CompositeOptions, x: u32, y: u32) -> [u8; 4] {
    doc.composite(&opts).unwrap().get_pixel(x, y).0
}

#[test]
fn reads_metadata_and_layers() {
    let mut spec = DocSpec::new(W, H, TS);
    spec.layers = vec![NodeSpec::Layer(red_square())];
    let doc = doc(&spec);
    assert_eq!((doc.meta.width, doc.meta.height, doc.meta.tile_size), (W, H, TS));
    assert_eq!(doc.meta.name.as_deref(), Some("Synthetic"));
    assert_eq!(doc.meta.author, None);
    assert_eq!(doc.meta.dpi, Some(132.0));
    assert_eq!(doc.meta.stroke_count, Some(42));
    assert_eq!(doc.grid(), (3, 2));
    let [Node::Layer(layer)] = doc.layers.as_slice() else { panic!("expected one layer") };
    assert_eq!(layer.display_name(), "Red");
    assert_eq!(doc.tile_count(layer), 1);
}

#[test]
fn every_codec_decodes_to_the_same_image() {
    let mut reference = None;
    for (codec, deflate) in [(TileCodec::Lz4, false), (TileCodec::Lz4Raw, false), (TileCodec::Lzo, false), (TileCodec::Lz4, true)] {
        let mut spec = DocSpec::new(W, H, TS);
        spec.codec = codec;
        spec.deflate_tiles = deflate;
        // Spans several tiles, including the cropped right and top edges.
        spec.layers = vec![NodeSpec::Layer(LayerSpec::new("Big", rect_layer(W, H, (5, 0, 290, 199), [10, 200, 30, 255])))];
        let img = doc(&spec).composite(&CompositeOptions::default()).unwrap();
        match &reference {
            None => reference = Some(img),
            Some(r) => assert_eq!(r, &img, "{codec:?} deflate={deflate}"),
        }
    }
}

#[test]
fn places_pixels_where_they_were_drawn() {
    let mut spec = DocSpec::new(W, H, TS);
    spec.layers = vec![NodeSpec::Layer(red_square())];
    let doc = doc(&spec);
    let img = doc.composite(&CompositeOptions::default()).unwrap();
    assert_eq!(img.dimensions(), (W, H));
    assert_eq!(img.get_pixel(10, 20).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(59, 59).0, [255, 0, 0, 255]);
    assert_eq!(img.get_pixel(60, 60).0, [255, 255, 255, 255]);
    assert_eq!(img.get_pixel(9, 20).0, [255, 255, 255, 255]);
    let Node::Layer(layer) = &doc.layers[0] else { unreachable!() };
    assert_eq!(doc.layer_bounds(layer).unwrap(), Some(Rect { x: 10, y: 20, width: 50, height: 40 }));
}

#[test]
fn background_can_be_hidden_or_skipped() {
    let mut spec = DocSpec::new(W, H, TS);
    spec.background = [0.0, 0.0, 1.0, 1.0];
    spec.layers = vec![NodeSpec::Layer(red_square())];
    let d = doc(&spec);
    assert_eq!(px(&d, CompositeOptions::default(), 0, 0), [0, 0, 255, 255]);
    assert_eq!(px(&d, CompositeOptions { background: false, orient: true }, 0, 0), [0, 0, 0, 0]);
    spec.background_hidden = true;
    assert_eq!(px(&doc(&spec), CompositeOptions::default(), 0, 0), [0, 0, 0, 0]);
}

#[test]
fn opacity_and_hidden_layers() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut half = red_square();
    half.opacity = 0.5;
    let mut hidden = LayerSpec::new("Hidden", rect_layer(W, H, (0, 0, W, H), [0, 255, 0, 255]));
    hidden.hidden = true;
    spec.layers = vec![NodeSpec::Layer(hidden), NodeSpec::Layer(half)];
    assert_eq!(px(&doc(&spec), CompositeOptions::default(), 20, 30), [255, 128, 128, 255]);
}

#[test]
fn clipped_layers_draw_only_over_their_base() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut blue = LayerSpec::new("Clip", rect_layer(W, H, (0, 0, W, H), [0, 0, 255, 255]));
    blue.clipped = true;
    let mut green = LayerSpec::new("Clip 2", rect_layer(W, H, (0, 0, 30, H), [0, 255, 0, 255]));
    green.clipped = true;
    // Top first: both clipped layers clip to the red square at the bottom.
    spec.layers = vec![NodeSpec::Layer(green), NodeSpec::Layer(blue), NodeSpec::Layer(red_square())];
    let d = doc(&spec);
    assert_eq!(px(&d, CompositeOptions::default(), 40, 30), [0, 0, 255, 255]);
    assert_eq!(px(&d, CompositeOptions::default(), 20, 30), [0, 255, 0, 255]);
    assert_eq!(px(&d, CompositeOptions::default(), 100, 100), [255, 255, 255, 255]);

    // A hidden base hides everything clipped to it.
    let mut d = d;
    let Node::Layer(base) = &mut d.layers[2] else { unreachable!() };
    base.hidden = true;
    assert_eq!(px(&d, CompositeOptions::default(), 40, 30), [255, 255, 255, 255]);
}

#[test]
fn masks_hide_pixels() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut layer = LayerSpec::new("Masked", rect_layer(W, H, (0, 0, W, H), [255, 0, 0, 255]));
    layer.mask = Some(GrayImage::from_fn(W, H, |x, _| Luma([if x < 150 { 255 } else { 0 }])));
    spec.layers = vec![NodeSpec::Layer(layer)];
    let d = doc(&spec);
    assert_eq!(px(&d, CompositeOptions::default(), 10, 10), [255, 0, 0, 255]);
    assert_eq!(px(&d, CompositeOptions::default(), 200, 10), [255, 255, 255, 255]);
    let Node::Layer(l) = &d.layers[0] else { unreachable!() };
    assert_eq!(d.layer_bounds(l).unwrap(), Some(Rect { x: 0, y: 0, width: 150, height: H }));
}

#[test]
fn groups_hide_and_isolate() {
    let group = |hidden, opacity| {
        let mut spec = DocSpec::new(W, H, TS);
        spec.layers = vec![NodeSpec::Group { name: "G".into(), hidden, opacity, children: vec![NodeSpec::Layer(red_square())] }];
        doc(&spec)
    };
    assert_eq!(px(&group(false, None), CompositeOptions::default(), 20, 30), [255, 0, 0, 255]);
    assert_eq!(px(&group(true, None), CompositeOptions::default(), 20, 30), [255, 255, 255, 255]);
    assert_eq!(px(&group(false, Some(0.5)), CompositeOptions::default(), 20, 30), [255, 128, 128, 255]);
    let d = group(false, None);
    let Node::Group(g) = &d.layers[0] else { panic!("expected a group") };
    assert_eq!(g.children.len(), 1);
}

#[test]
fn multiply_blends_with_backdrop() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut top = LayerSpec::new("Mul", rect_layer(W, H, (0, 0, W, H), [128, 255, 255, 255]));
    top.blend = BlendMode::Multiply.id();
    spec.layers = vec![NodeSpec::Layer(top), NodeSpec::Layer(LayerSpec::new("Base", rect_layer(W, H, (0, 0, W, H), [200, 100, 50, 255])))];
    assert_eq!(px(&doc(&spec), CompositeOptions::default(), 5, 5), [100, 100, 50, 255]);
}

#[test]
fn unknown_blend_ids_fall_back_to_normal() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut layer = red_square();
    layer.blend = 99;
    spec.layers = vec![NodeSpec::Layer(layer)];
    let d = doc(&spec);
    let Node::Layer(l) = &d.layers[0] else { unreachable!() };
    assert_eq!(l.blend, BlendMode::Unknown(99));
    assert_eq!(px(&d, CompositeOptions::default(), 20, 30), [255, 0, 0, 255]);
}

#[test]
fn orientation_and_flips_apply_to_exports() {
    let mark = |spec: &mut DocSpec| spec.layers = vec![NodeSpec::Layer(LayerSpec::new("Dot", rect_layer(W, H, (0, 0, 1, 1), [255, 0, 0, 255])))];
    let red = Rgba([255, 0, 0, 255]);

    let mut spec = DocSpec::new(W, H, TS);
    mark(&mut spec);
    spec.orientation = 4; // 90° clockwise
    let d = doc(&spec);
    assert_eq!(d.meta.orientation, Orientation::Clockwise90);
    let img = d.composite(&CompositeOptions::default()).unwrap();
    assert_eq!(img.dimensions(), (H, W));
    assert_eq!(*img.get_pixel(H - 1, 0), red);
    let Node::Layer(l) = &d.layers[0] else { unreachable!() };
    assert_eq!(d.layer_bounds(l).unwrap(), Some(Rect { x: H - 1, y: 0, width: 1, height: 1 }));

    spec.orientation = 3; // 270° clockwise
    let img = doc(&spec).composite(&CompositeOptions::default()).unwrap();
    assert_eq!(*img.get_pixel(0, W - 1), red);

    spec.orientation = 1;
    spec.flipped_horizontally = true;
    let img = doc(&spec).composite(&CompositeOptions::default()).unwrap();
    assert_eq!(*img.get_pixel(W - 1, 0), red);
    let unoriented = doc(&spec).composite(&CompositeOptions { background: true, orient: false }).unwrap();
    assert_eq!(*unoriented.get_pixel(0, 0), red);
}

#[test]
fn info_serialises() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut clipped = LayerSpec::new("Clip", rect_layer(W, H, (0, 0, 5, 5), [0, 0, 255, 255]));
    clipped.clipped = true;
    spec.layers =
        vec![NodeSpec::Group { name: "Folder".into(), hidden: false, opacity: None, children: vec![NodeSpec::Layer(clipped), NodeSpec::Layer(red_square())] }];
    let info = doc(&spec).info().unwrap();
    assert_eq!(info.layer_count, 2);
    let json = serde_json::to_value(&info).unwrap();
    assert_eq!(json["width"], W);
    assert_eq!(json["layers"][0]["type"], "group");
    assert_eq!(json["layers"][0]["children"][0]["clipped"], true);
    assert_eq!(json["layers"][0]["children"][1]["bounds"]["width"], 50);
    assert_eq!(json["layers"][0]["children"][1]["blend"], "normal");
}

#[test]
fn psd_round_trips_through_an_independent_reader() {
    let mut spec = DocSpec::new(W, H, TS);
    let mut clipped = LayerSpec::new("Clipped ✏️", rect_layer(W, H, (0, 0, W, H), [0, 0, 255, 255]));
    clipped.clipped = true;
    clipped.blend = BlendMode::Screen.id();
    clipped.opacity = 0.5;
    let mut hidden = LayerSpec::new("Hidden", rect_layer(W, H, (100, 100, 10, 10), [0, 255, 0, 255]));
    hidden.hidden = true;
    spec.layers = vec![
        NodeSpec::Layer(hidden),
        NodeSpec::Group { name: "Folder".into(), hidden: false, opacity: None, children: vec![NodeSpec::Layer(clipped), NodeSpec::Layer(red_square())] },
    ];
    let d = doc(&spec);
    let mut bytes = Vec::new();
    d.export_to(&mut bytes, Format::Psd, &ExportOptions::default()).unwrap();

    let psd = psd::Psd::from_bytes(&bytes).expect("psd crate parses our output");
    assert_eq!((psd.width(), psd.height()), (W, H));
    let names: Vec<&str> = psd.layers().iter().map(|l| l.name()).collect();
    // Listed top-most first, with names read from the Unicode `luni` block.
    assert_eq!(names, ["Hidden", "Clipped ✏️", "Red", "Background"]);

    let red = psd.layer_by_name("Red").unwrap();
    assert_eq!((red.layer_left(), red.layer_top(), red.width(), red.height()), (10, 20, 50, 40));
    // The `psd` crate inverts two flags relative to Photoshop: it reads bit 1 as
    // "visible" (Photoshop: hidden) and `is_clipping_mask` means "is a clip base".
    assert!(!red.visible());
    assert!(red.is_clipping_mask());
    let clip = psd.layer_by_name("Clipped ✏️").unwrap();
    assert!(!clip.is_clipping_mask());
    assert_eq!(clip.opacity(), 128);
    assert_eq!(format!("{:?}", clip.blend_mode()), "Screen");
    assert!(psd.layer_by_name("Hidden").unwrap().visible());

    let groups: Vec<&str> = psd.groups().values().map(|g| g.name()).collect();
    assert_eq!(groups, ["Folder"]);
    assert_eq!(psd.get_group_sub_layers(&psd.group_ids_in_order()[0]).unwrap().len(), 2);

    let merged = d.composite(&CompositeOptions::default()).unwrap();
    assert_eq!(psd.rgba(), merged.into_raw());
}

#[test]
fn png_and_jpeg_encode() {
    let mut spec = DocSpec::new(W, H, TS);
    spec.layers = vec![NodeSpec::Layer(red_square())];
    let d = doc(&spec);
    for (format, magic) in [(Format::Png, &b"\x89PNG"[..]), (Format::Jpeg, &b"\xff\xd8"[..])] {
        let mut bytes = Vec::new();
        d.export_to(&mut bytes, format, &ExportOptions::default()).unwrap();
        assert!(bytes.starts_with(magic), "{format:?}");
        let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (W, H));
    }
}

#[test]
fn rejects_non_procreate_zips() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("hello.txt", zip::write::SimpleFileOptions::default()).unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let err = Document::from_bytes(bytes).err().expect("should fail");
    assert!(err.to_string().contains("Document.archive"), "{err}");
    assert!(Document::from_bytes(b"not a zip".to_vec()).is_err());
}
