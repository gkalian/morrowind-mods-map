//! The icons of Skyrim's map markers, drawn from the game's interface movie `map.swf` (ADR 0005).
//!
//! The movie's class `Map.MapMarker` keeps an array `IconTypes`: the name of the exported symbol
//! for each map marker type, by the number a marker's `TNAM` holds. Each symbol is a clip whose
//! first frame shows the icon as filled shapes; that frame becomes an SVG.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use anyhow::{anyhow, Result};
use swf::avm1::read::Reader;
use swf::avm1::types::{Action, Value};
use swf::{CharacterId, FillStyle, PlaceObjectAction, ShapeRecord, Tag};

/// Twips in a pixel of the movie.
const TWIPS: f64 = 20.0;

/// The icon of one map marker type.
#[derive(Debug, Clone, PartialEq)]
pub struct Icon {
    /// A file name for it, without extension: the symbol's name without `Marker`, in lower case.
    pub name: String,
    pub svg: String,
}

/// The icon of each map marker type, by its number. `None` for a type whose symbol the movie
/// lacks or that shows nothing, as the type for no icon at all does.
pub fn marker_icons(movie: &[u8]) -> Result<Vec<Option<Icon>>> {
    let buffer = swf::decompress_swf(movie).map_err(|error| anyhow!("map.swf: {error}"))?;
    let swf = swf::parse_swf(&buffer).map_err(|error| anyhow!("map.swf: {error}"))?;
    let version = swf.header.version();

    let mut characters: HashMap<CharacterId, &Tag> = HashMap::new();
    let mut exports: HashMap<String, CharacterId> = HashMap::new();
    for tag in &swf.tags {
        match tag {
            Tag::DefineShape(shape) => {
                characters.insert(shape.id, tag);
            }
            Tag::DefineSprite(sprite) => {
                characters.insert(sprite.id, tag);
            }
            Tag::ExportAssets(assets) => {
                for asset in assets {
                    exports.insert(asset.name.to_str_lossy(swf::UTF_8).into_owned(), asset.id);
                }
            }
            _ => {}
        }
    }

    let types = icon_types(&swf.tags, version).ok_or_else(|| anyhow!("map.swf has no array IconTypes"))?;
    Ok(types
        .iter()
        .map(|symbol| {
            let id = *exports.get(symbol)?;
            let svg = Drawing::of(&characters, id).svg()?;
            let name = symbol.strip_suffix("Marker").unwrap_or(symbol).to_ascii_lowercase();
            Some(Icon { name, svg })
        })
        .collect())
}

/// The strings of the array that the movie's ActionScript assigns to a member `IconTypes`.
fn icon_types(tags: &[Tag], version: u8) -> Option<Vec<String>> {
    for tag in tags {
        let found = match tag {
            Tag::DoAction(code) => assigned_array(code, version, "IconTypes"),
            Tag::DoInitAction { action_data, .. } => assigned_array(action_data, version, "IconTypes"),
            Tag::DefineSprite(sprite) => icon_types(&sprite.tags, version),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// A value on the stack of the ActionScript machine, as far as finding an array needs.
#[derive(Clone)]
enum Item {
    Text(String),
    Number(f64),
    Array(Vec<Item>),
    Other,
}

/// Follows the pushes of a piece of ActionScript well enough to see `object.member = [...]`.
/// Any action it does not know empties its stack, which only loses values it would not need.
fn assigned_array(code: &[u8], version: u8, member: &str) -> Option<Vec<String>> {
    let mut reader = Reader::new(code, version);
    let mut pool: Vec<String> = Vec::new();
    let mut stack: Vec<Item> = Vec::new();
    while let Ok(action) = reader.read_action() {
        match action {
            Action::End => break,
            Action::ConstantPool(constants) => {
                pool = constants.strings.iter().map(|text| text.to_str_lossy(swf::UTF_8).into_owned()).collect();
            }
            Action::Push(push) => stack.extend(push.values.iter().map(|value| match value {
                Value::Str(text) => Item::Text(text.to_str_lossy(swf::UTF_8).into_owned()),
                Value::ConstantPool(index) => pool.get(*index as usize).cloned().map_or(Item::Other, Item::Text),
                Value::Int(number) => Item::Number(*number as f64),
                Value::Float(number) => Item::Number(*number as f64),
                Value::Double(number) => Item::Number(*number),
                _ => Item::Other,
            })),
            // `[a, b]` and `new Array(a, b)`: the count on top, under it the elements, the first
            // element pushed last.
            Action::InitArray => {
                let array = pop_array(&mut stack)?;
                stack.push(array);
            }
            Action::NewObject => {
                let class = stack.pop();
                let object = match class {
                    Some(Item::Text(class)) if class == "Array" => pop_array(&mut stack)?,
                    _ => {
                        stack.clear();
                        Item::Other
                    }
                };
                stack.push(object);
            }
            Action::SetMember => {
                let value = stack.pop();
                let name = stack.pop();
                stack.pop();
                if let (Some(Item::Array(items)), Some(Item::Text(name))) = (value, name) {
                    if name == member {
                        return items.into_iter().map(|item| if let Item::Text(text) = item { Some(text) } else { None }).collect();
                    }
                }
            }
            Action::DefineFunction(function) => {
                if let Some(found) = assigned_array(function.actions, version, member) {
                    return Some(found);
                }
                stack.clear();
            }
            Action::DefineFunction2(function) => {
                if let Some(found) = assigned_array(function.actions, version, member) {
                    return Some(found);
                }
                stack.clear();
            }
            _ => stack.clear(),
        }
    }
    None
}

fn pop_array(stack: &mut Vec<Item>) -> Option<Item> {
    let Some(Item::Number(count)) = stack.pop() else { return None };
    let count = count as usize;
    if count > stack.len() {
        return None;
    }
    Some(Item::Array(stack.drain(stack.len() - count..).rev().collect()))
}

/// An affine transform of the movie: `x' = a x + c y + tx`, `y' = b x + d y + ty`, in twips.
#[derive(Debug, Clone, Copy)]
struct Transform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

impl Transform {
    const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, tx: 0.0, ty: 0.0 };

    fn of(matrix: &swf::Matrix) -> Self {
        Self {
            a: matrix.a.to_f64(),
            b: matrix.b.to_f64(),
            c: matrix.c.to_f64(),
            d: matrix.d.to_f64(),
            tx: matrix.tx.get() as f64,
            ty: matrix.ty.get() as f64,
        }
    }

    /// This transform applied after `inner`.
    fn then(self, inner: Self) -> Self {
        Self {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            tx: self.a * inner.tx + self.c * inner.ty + self.tx,
            ty: self.b * inner.tx + self.d * inner.ty + self.ty,
        }
    }

    fn apply(self, (x, y): Point) -> [f64; 2] {
        let (x, y) = (x as f64, y as f64);
        [self.a * x + self.c * y + self.tx, self.b * x + self.d * y + self.ty]
    }
}

type Point = (i32, i32);

/// One edge of a shape, in the shape's own twips: straight or a quadratic curve.
#[derive(Debug, Clone, Copy)]
struct Edge {
    from: Point,
    control: Option<Point>,
    to: Point,
}

impl Edge {
    fn reversed(self) -> Self {
        Self { from: self.to, control: self.control, to: self.from }
    }
}

/// The filled areas of a clip's first frame, as SVG paths in pixels.
#[derive(Default)]
struct Drawing {
    paths: Vec<String>,
    min: [f64; 2],
    max: [f64; 2],
}

impl Drawing {
    fn of(characters: &HashMap<CharacterId, &Tag>, id: CharacterId) -> Self {
        let mut drawing = Self { paths: Vec::new(), min: [f64::MAX; 2], max: [f64::MIN; 2] };
        drawing.draw(characters, id, Transform::IDENTITY, 0);
        drawing
    }

    fn draw(&mut self, characters: &HashMap<CharacterId, &Tag>, id: CharacterId, transform: Transform, depth: usize) {
        // A clip that holds itself would never end.
        if depth > 16 {
            return;
        }
        match characters.get(&id) {
            Some(Tag::DefineShape(shape)) => self.shape(shape, transform),
            Some(Tag::DefineSprite(sprite)) => {
                // What the first frame shows, by depth.
                let mut shown: BTreeMap<u16, (CharacterId, Transform)> = BTreeMap::new();
                for tag in sprite.tags.iter().take_while(|tag| !matches!(tag, Tag::ShowFrame)) {
                    match tag {
                        Tag::PlaceObject(place) => {
                            let matrix = place.matrix.as_ref().map(Transform::of);
                            match place.action {
                                PlaceObjectAction::Place(child) | PlaceObjectAction::Replace(child) => {
                                    let kept = shown.get(&place.depth).map(|&(_, transform)| transform);
                                    shown.insert(place.depth, (child, matrix.or(kept).unwrap_or(Transform::IDENTITY)));
                                }
                                PlaceObjectAction::Modify => {
                                    if let (Some(entry), Some(matrix)) = (shown.get_mut(&place.depth), matrix) {
                                        entry.1 = matrix;
                                    }
                                }
                                PlaceObjectAction::None => {}
                            }
                        }
                        Tag::RemoveObject(remove) => {
                            shown.remove(&remove.depth);
                        }
                        _ => {}
                    }
                }
                for (child, inner) in shown.into_values() {
                    self.draw(characters, child, transform.then(inner), depth + 1);
                }
            }
            _ => {}
        }
    }

    /// Joins the edges of each fill of a shape into closed outlines. An edge has its fill on
    /// the right when it is the edge's `fill_style_1` and on the left when it is `fill_style_0`:
    /// turned so every fill lies on the same side, the edges of a fill meet end to start.
    fn shape(&mut self, shape: &swf::Shape, transform: Transform) {
        let mut fills: Vec<FillStyle> = shape.styles.fill_styles.clone();
        // Global indices of the fills: 1-based in the shape, offset by any new style lists.
        let mut base = 0;
        let mut edges: BTreeMap<usize, Vec<Edge>> = BTreeMap::new();
        let (mut fill_0, mut fill_1) = (0usize, 0usize);
        let mut at: Point = (0, 0);
        for record in &shape.shape {
            let edge = match record {
                ShapeRecord::StyleChange(change) => {
                    if let Some(styles) = &change.new_styles {
                        base = fills.len();
                        fills.extend(styles.fill_styles.iter().cloned());
                        (fill_0, fill_1) = (0, 0);
                    }
                    if let Some(point) = change.move_to {
                        at = (point.x.get(), point.y.get());
                    }
                    if let Some(style) = change.fill_style_0 {
                        fill_0 = if style == 0 { 0 } else { base + style as usize };
                    }
                    if let Some(style) = change.fill_style_1 {
                        fill_1 = if style == 0 { 0 } else { base + style as usize };
                    }
                    continue;
                }
                ShapeRecord::StraightEdge { delta } => {
                    let to = (at.0 + delta.dx.get(), at.1 + delta.dy.get());
                    Edge { from: at, control: None, to }
                }
                ShapeRecord::CurvedEdge { control_delta, anchor_delta } => {
                    let control = (at.0 + control_delta.dx.get(), at.1 + control_delta.dy.get());
                    let to = (control.0 + anchor_delta.dx.get(), control.1 + anchor_delta.dy.get());
                    Edge { from: at, control: Some(control), to }
                }
            };
            at = edge.to;
            if fill_1 != 0 {
                edges.entry(fill_1).or_default().push(edge);
            }
            if fill_0 != 0 {
                edges.entry(fill_0).or_default().push(edge.reversed());
            }
        }

        for (fill, edges) in edges {
            let Some(FillStyle::Color(color)) = fills.get(fill - 1) else { continue };
            // A fill nobody can see, such as the area a clip takes clicks in.
            if color.a == 0 {
                continue;
            }
            let mut path = String::new();
            for outline in outlines(&edges) {
                let first = outline[0].from;
                self.point(&mut path, 'M', transform.apply(first));
                for edge in &outline {
                    match edge.control {
                        Some(control) => {
                            self.point(&mut path, 'Q', transform.apply(control));
                            self.point(&mut path, ' ', transform.apply(edge.to));
                        }
                        None => self.point(&mut path, 'L', transform.apply(edge.to)),
                    }
                }
                if outline.last().map(|edge| edge.to) == Some(first) {
                    path.push('Z');
                }
            }
            let opacity = if color.a == 255 { String::new() } else { format!(" fill-opacity=\"{}\"", number(color.a as f64 / 255.0)) };
            self.paths.push(format!("<path fill=\"#{:02x}{:02x}{:02x}\"{opacity} d=\"{path}\"/>", color.r, color.g, color.b));
        }
    }

    /// Writes a point in pixels after a path command, or after a space to go on with the last
    /// command, widening the bounds to take it in.
    fn point(&mut self, path: &mut String, command: char, [x, y]: [f64; 2]) {
        let (x, y) = (x / TWIPS, y / TWIPS);
        self.min = [self.min[0].min(x), self.min[1].min(y)];
        self.max = [self.max[0].max(x), self.max[1].max(y)];
        path.push(command);
        let _ = write!(path, "{} {}", number(x), number(y));
    }

    /// The drawing as an SVG document of its own size; `None` when nothing in it shows.
    fn svg(&self) -> Option<String> {
        if self.paths.is_empty() {
            return None;
        }
        let [width, height] = [self.max[0] - self.min[0], self.max[1] - self.min[1]];
        Some(format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">{}</svg>\n",
            number(self.min[0]),
            number(self.min[1]),
            number(width),
            number(height),
            number(width),
            number(height),
            self.paths.concat()
        ))
    }
}

/// The edges of one fill joined end to start into outlines. Each edge is used once; an outline
/// that cannot be closed ends where its edges run out.
fn outlines(edges: &[Edge]) -> Vec<Vec<Edge>> {
    let mut starting: HashMap<Point, Vec<usize>> = HashMap::new();
    for (index, edge) in edges.iter().enumerate() {
        starting.entry(edge.from).or_default().push(index);
    }
    let mut used = vec![false; edges.len()];
    let mut outlines = Vec::new();
    for first in 0..edges.len() {
        if used[first] {
            continue;
        }
        let mut outline = Vec::new();
        let mut current = first;
        loop {
            used[current] = true;
            outline.push(edges[current]);
            if edges[current].to == edges[first].from {
                break;
            }
            let next = starting.get(&edges[current].to).and_then(|candidates| candidates.iter().copied().find(|&index| !used[index]));
            match next {
                Some(next) => current = next,
                None => break,
            }
        }
        outlines.push(outline);
    }
    outlines
}

/// A number with at most two decimals and no trailing zeros.
fn number(value: f64) -> String {
    let text = format!("{:.2}", value);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".to_string() } else { text.to_string() }
}

#[cfg(test)]
#[path = "../tests/skyrim_icons.rs"]
mod tests;
