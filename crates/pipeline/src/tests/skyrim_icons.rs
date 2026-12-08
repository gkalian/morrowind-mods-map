use super::*;

use swf::avm1::types::{ConstantPool, DefineFunction2, FunctionFlags, Push};
use swf::avm1::write::Writer;
use swf::{Color, ExportedAsset, Fixed16, Matrix, PointDelta, RemoveObject, Shape, ShapeFlag, ShapeStyles, Sprite, StyleChangeData, SwfStr, Twips};

const VERSION: u8 = 15;

fn text(value: &str) -> &SwfStr {
    SwfStr::from_utf8_str(value)
}

/// ActionScript bytecode of `actions`, ended.
fn code(actions: &[Action]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = Writer::new(&mut out, VERSION);
    for action in actions {
        writer.write_action(action).unwrap();
    }
    writer.write_action(&Action::End).unwrap();
    out
}

/// `object.IconTypes = new Array(...symbols)` in the body of a function, as `Map.MapMarker` has it.
fn icon_types_code(symbols: &[&str]) -> Vec<u8> {
    let mut values = vec![Value::Str(text("proto")), Value::ConstantPool(0)];
    values.extend(symbols.iter().rev().map(|symbol| Value::Str(text(symbol))));
    values.extend([Value::Int(symbols.len() as i32), Value::ConstantPool(1)]);
    let body = code(&[
        Action::ConstantPool(ConstantPool { strings: vec![text("IconTypes"), text("Array")] }),
        Action::Push(Push { values }),
        Action::NewObject,
        Action::SetMember,
    ]);
    code(&[Action::DefineFunction2(DefineFunction2 {
        name: text(""),
        register_count: 1,
        params: Vec::new(),
        flags: FunctionFlags::empty(),
        actions: &body,
    })])
}

fn style(move_to: Option<(i32, i32)>, fill_0: Option<u32>, fill_1: Option<u32>) -> ShapeRecord {
    ShapeRecord::StyleChange(Box::new(StyleChangeData {
        move_to: move_to.map(|(x, y)| swf::Point::new(Twips::new(x), Twips::new(y))),
        fill_style_0: fill_0,
        fill_style_1: fill_1,
        line_style: None,
        new_styles: None,
    }))
}

fn line(dx: i32, dy: i32) -> ShapeRecord {
    ShapeRecord::StraightEdge { delta: PointDelta::new(Twips::new(dx), Twips::new(dy)) }
}

fn curve(control: (i32, i32), anchor: (i32, i32)) -> ShapeRecord {
    ShapeRecord::CurvedEdge {
        control_delta: PointDelta::new(Twips::new(control.0), Twips::new(control.1)),
        anchor_delta: PointDelta::new(Twips::new(anchor.0), Twips::new(anchor.1)),
    }
}

fn shape(id: CharacterId, fills: &[Color], shape: Vec<ShapeRecord>) -> Tag<'static> {
    Tag::DefineShape(Box::new(Shape {
        version: 3,
        id,
        shape_bounds: Default::default(),
        edge_bounds: Default::default(),
        flags: ShapeFlag::empty(),
        styles: ShapeStyles { fill_styles: fills.iter().cloned().map(FillStyle::Color).collect(), line_styles: Vec::new() },
        shape,
    }))
}

fn place(depth: u16, id: CharacterId, matrix: Option<Matrix>) -> Tag<'static> {
    Tag::PlaceObject(Box::new(swf::PlaceObject {
        version: 2,
        action: PlaceObjectAction::Place(id),
        depth,
        matrix,
        color_transform: None,
        ratio: None,
        name: None,
        clip_depth: None,
        class_name: None,
        filters: None,
        background_color: None,
        blend_mode: None,
        clip_actions: None,
        has_image: false,
        is_bitmap_cached: None,
        is_visible: None,
        amf_data: None,
    }))
}

fn sprite(id: CharacterId, tags: Vec<Tag<'static>>) -> Tag<'static> {
    Tag::DefineSprite(Sprite { id, num_frames: 1, tags })
}

fn movie(tags: &[Tag]) -> Vec<u8> {
    let mut out = Vec::new();
    swf::write_swf(&swf::Header::default_with_swf_version(VERSION), tags, &mut out).unwrap();
    out
}

/// A movie with three marker types: one without a symbol, a cave drawn in two colours behind
/// an invisible hit area, and a door whose first frame shows nothing.
fn markers_movie() -> Vec<u8> {
    let black = Color::from_rgb(0x000000, 255);
    let grey = Color::from_rgb(0xbcbec0, 255);
    let types = icon_types_code(&["EmptyMarker", "CaveMarker", "DoorMarker"]);
    movie(&[
        // A black square 20 pixels wide, its left side curved, with a grey square in a hole.
        shape(1, &[black, grey], vec![
            style(Some((0, 0)), None, Some(1)),
            line(400, 0),
            line(0, 400),
            line(-400, 0),
            curve((-100, -200), (100, -200)),
            style(Some((100, 100)), Some(1), Some(2)),
            line(200, 0),
            line(0, 200),
            line(-200, 0),
            line(0, -200),
        ]),
        // The hit area, far larger than the icon.
        shape(2, &[Color::from_rgb(0xffffff, 0)], vec![
            style(Some((-4000, -4000)), None, Some(1)),
            line(8000, 0),
            line(0, 8000),
            line(-8000, 0),
            line(0, -8000),
        ]),
        // The wrapper the icon sits in: half size.
        sprite(4, vec![place(1, 1, Some(Matrix { a: Fixed16::from_f64(0.5), d: Fixed16::from_f64(0.5), ..Matrix::IDENTITY })), Tag::ShowFrame]),
        sprite(3, vec![
            place(1, 4, Some(Matrix::translate(Twips::from_pixels(-10.0), Twips::from_pixels(-10.0)))),
            place(2, 2, None),
            Tag::ShowFrame,
            place(3, 1, None),
            Tag::ShowFrame,
        ]),
        sprite(5, vec![place(1, 1, None), Tag::RemoveObject(RemoveObject { depth: 1, character_id: None }), Tag::ShowFrame]),
        Tag::ExportAssets(vec![ExportedAsset { id: 3, name: text("CaveMarker") }, ExportedAsset { id: 5, name: text("DoorMarker") }]),
        Tag::DoInitAction { id: 3, action_data: &types },
    ])
}

#[test]
fn icons_follow_the_icon_types_of_the_movie() {
    let icons = marker_icons(&markers_movie()).unwrap();
    assert_eq!(icons.len(), 3);
    assert_eq!(icons[0], None, "a type whose symbol is not exported");
    assert_eq!(icons[2], None, "a symbol whose first frame shows nothing");
    let cave = icons[1].as_ref().unwrap();
    assert_eq!(cave.name, "cave");
    // Half size, moved 10 pixels up and left; the hit area does not show nor widen the box.
    assert_eq!(
        cave.svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-12.5 -10 12.5 10\" width=\"12.5\" height=\"10\">\
         <path fill=\"#000000\" d=\"M-10 -10L0 -10L0 0L-10 0Q-12.5 -5 -10 -10ZM-2.5 -7.5L-7.5 -7.5L-7.5 -2.5L-2.5 -2.5L-2.5 -7.5Z\"/>\
         <path fill=\"#bcbec0\" d=\"M-7.5 -7.5L-2.5 -7.5L-2.5 -2.5L-7.5 -2.5L-7.5 -7.5Z\"/></svg>\n"
    );
}

#[test]
fn a_movie_without_icon_types_is_an_error() {
    let error = marker_icons(&movie(&[Tag::ShowFrame])).unwrap_err();
    assert!(error.to_string().contains("IconTypes"), "{error}");
}

#[test]
fn an_array_literal_is_found_too() {
    let push = |values: Vec<Value<'static>>| Action::Push(Push { values });
    let literal = code(&[
        push(vec![Value::Str(text("proto")), Value::Str(text("IconTypes")), Value::Str(text("B")), Value::Str(text("A")), Value::Int(2)]),
        Action::InitArray,
        Action::SetMember,
    ]);
    assert_eq!(assigned_array(&literal, VERSION, "IconTypes"), Some(vec!["A".to_string(), "B".to_string()]));
    assert_eq!(assigned_array(&literal, VERSION, "Other"), None);

    // An action it does not follow forgets the stack rather than misreading it.
    let broken = code(&[
        push(vec![Value::Str(text("proto")), Value::Str(text("IconTypes")), Value::Str(text("A")), Value::Int(1)]),
        Action::Add2,
        Action::InitArray,
        Action::SetMember,
    ]);
    assert_eq!(assigned_array(&broken, VERSION, "IconTypes"), None);
}

#[test]
fn numbers_are_short() {
    assert_eq!(number(2.0), "2");
    assert_eq!(number(1.5), "1.5");
    assert_eq!(number(1.239), "1.24");
    assert_eq!(number(-0.001), "0");
}
