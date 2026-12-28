use gpui::{prelude::*, *};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(field, [Backspace, Delete, Left, Right, SelectLeft, SelectRight, SelectAll, Home, End, Paste, Cut, Copy, Up, Down, Enter]);
pub fn bind_keys(cx: &mut App) {
    let c = Some("Field");
    cx.bind_keys([KeyBinding::new("backspace", Backspace, c), KeyBinding::new("delete", Delete, c), KeyBinding::new("left", Left, c), KeyBinding::new("right", Right, c), KeyBinding::new("shift-left", SelectLeft, c), KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("ctrl-a", SelectAll, c), KeyBinding::new("home", Home, c), KeyBinding::new("end", End, c), KeyBinding::new("ctrl-v", Paste, c), KeyBinding::new("ctrl-x", Cut, c), KeyBinding::new("ctrl-c", Copy, c), KeyBinding::new("up", Up, c), KeyBinding::new("down", Down, c), KeyBinding::new("enter", Enter, c)]);
}
#[derive(Clone, Copy, PartialEq)]
pub enum Sort { Count, Big, Text }
pub enum Event { Edit, Done }

pub struct Field { pub focus: FocusHandle, pub text: SharedString, pub hint: SharedString, pub bad: bool, sort: Sort, sel: Range<usize>, back: bool, marked: Option<Range<usize>>, line: Option<ShapedLine>, bounds: Option<Bounds<Pixels>>, scroll: Pixels, dragging: bool, _subs: Vec<Subscription> }
impl EventEmitter<Event> for Field {}

impl Field {
    pub fn new(sort: Sort, text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle().tab_index(0).tab_stop(true);
        let subs = vec![
            cx.on_focus(&focus, window, |f, _, cx| { if f.sort != Sort::Text { f.all(cx); } cx.notify(); }),
            cx.on_blur(&focus, window, |f, _, cx| { f.dragging = false; f.marked = None; f.sel = 0..0; cx.emit(Event::Done); cx.notify(); }),
        ];
        Field { focus, text: text.into(), hint: "".into(), bad: false, sort, sel: 0..0, back: false, marked: None, line: None, bounds: None, scroll: px(0.0), dragging: false, _subs: subs }
    }
    pub fn set(&mut self, text: String, cx: &mut Context<Self>) { if self.text.as_ref() != text { self.text = text.into(); let n = self.text.len(); self.sel = n..n; self.back = false; self.marked = None; cx.notify(); } }
    pub fn all(&mut self, cx: &mut Context<Self>) { self.sel = 0..self.text.len(); self.back = false; cx.notify(); }
    pub fn number(&self) -> f64 { self.text.replace(',', ".").trim().parse().unwrap_or(0.0) }

    fn head(&self) -> usize { if self.back { self.sel.start } else { self.sel.end } }
    fn go(&mut self, at: usize, cx: &mut Context<Self>) { self.sel = at..at; self.back = false; cx.notify(); }
    fn stretch(&mut self, at: usize, cx: &mut Context<Self>) { if self.back { self.sel.start = at } else { self.sel.end = at } if self.sel.end < self.sel.start { self.back = !self.back; self.sel = self.sel.end..self.sel.start; } cx.notify(); }
    fn before(&self, at: usize) -> usize { self.text.grapheme_indices(true).rev().find_map(|(i, _)| (i < at).then_some(i)).unwrap_or(0) }
    fn after(&self, at: usize) -> usize { self.text.grapheme_indices(true).find_map(|(i, _)| (i > at).then_some(i)).unwrap_or(self.text.len()) }
    fn at(&self, p: Point<Pixels>) -> usize { match (&self.bounds, &self.line) { (Some(b), Some(l)) if !self.text.is_empty() => l.closest_index_for_x(p.x - b.left() + self.scroll).min(self.text.len()), _ => 0 } }
    fn step(&mut self, up: bool, cx: &mut Context<Self>) {
        let k = match self.sort { Sort::Text => return, Sort::Count => 1.0, Sort::Big => 500.0 }; let v = (self.number() + if up { k } else { -k }).max(if self.sort == Sort::Count { 1.0 } else { 0.0 }).min(999_999_999.0);
        self.set(balancer_core::fmt(v), cx); self.sel = 0..self.text.len(); cx.emit(Event::Edit);
    }
    fn copy(&self, cx: &mut Context<Self>) -> bool { if self.sel.is_empty() { return false; } cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.sel.clone()].to_string())); true }

    fn from16(&self, at: usize) -> usize { let (mut a, mut b) = (0, 0); for c in self.text.chars() { if b >= at { break; } b += c.len_utf16(); a += c.len_utf8(); } a }
    fn to16(&self, at: usize) -> usize { let (mut a, mut b) = (0, 0); for c in self.text.chars() { if a >= at { break; } a += c.len_utf8(); b += c.len_utf16(); } b }
    fn range16(&self, r: &Range<usize>) -> Range<usize> { self.to16(r.start)..self.to16(r.end) }
    fn range8(&self, r: &Range<usize>) -> Range<usize> { self.from16(r.start)..self.from16(r.end) }
    fn put(&mut self, range: Option<Range<usize>>, new: &str, cx: &mut Context<Self>) -> (usize, usize) {
        let r = range.map(|r| self.range8(&r)).or(self.marked.clone()).unwrap_or(self.sel.clone());
        let mut new: String = new.chars().filter(|c| match self.sort { Sort::Count => c.is_ascii_digit(), Sort::Big => c.is_ascii_digit(), Sort::Text => !c.is_control() }).collect();
        let most = if self.sort == Sort::Text { 60 } else { 9 }; let room = most - (self.text.chars().count() - self.text[r.clone()].chars().count()).min(most); if new.chars().count() > room { new = new.chars().take(room).collect(); }
        self.text = format!("{}{new}{}", &self.text[..r.start], &self.text[r.end..]).into(); let end = r.start + new.len(); self.sel = end..end; self.back = false; cx.emit(Event::Edit); cx.notify(); (r.start, end)
    }
}
impl EntityInputHandler for Field {
    fn text_for_range(&mut self, r: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> { let r = self.range8(&r); actual.replace(self.range16(&r)); Some(self.text[r].to_string()) }
    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> { Some(UTF16Selection { range: self.range16(&self.sel), reversed: self.back }) }
    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) { self.sel = self.range8(&r); self.back = false; cx.notify(); }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { Some(self.text.encode_utf16().count()) }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> { self.marked.as_ref().map(|r| self.range16(r)) }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) { self.marked = None; cx.notify(); }
    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) { self.put(r, new, cx); self.marked = None; }
    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) { let (a, b) = self.put(r, new, cx); self.marked = (b > a).then_some(a..b); }
    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> { let l = self.line.as_ref()?; let r = self.range8(&r); Some(Bounds::from_corners(point(b.left() + l.x_for_index(r.start) - self.scroll, b.top()), point(b.left() + l.x_for_index(r.end) - self.scroll, b.bottom()))) }
    fn selection_bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, w: &mut Window, cx: &mut Context<Self>) -> Vec<Bounds<Pixels>> { self.bounds_for_range(r, b, w, cx).into_iter().collect() }
    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> { Some(self.to16(self.at(p))) }
}

struct Line(Entity<Field>);
impl Element for Line {
    type RequestLayoutState = (); type PrepaintState = (ShapedLine, Pixels, Option<PaintQuad>, Option<PaintQuad>);
    fn id(&self) -> Option<ElementId> { None }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> { None }
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) { let mut s = Style::default(); s.size.width = relative(1.0).into(); s.size.height = window.line_height().into(); (window.request_layout(s, [], cx), ()) }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        let f = self.0.read(cx); let style = window.text_style(); let empty = f.text.is_empty(); let shown = if empty { f.hint.clone() } else { f.text.clone() };
        let run = TextRun { len: shown.len(), font: style.font(), color: if empty { style.color.opacity(0.5) } else { style.color }, background_color: None, underline: f.marked.as_ref().filter(|_| !empty).map(|_| UnderlineStyle { color: Some(style.color), thickness: px(1.0), wavy: false }), strikethrough: None };
        let line = window.text_system().shape_line(shown, style.font_size.to_pixels(window.rem_size()), &[run], None);
        let x = if empty { px(0.0) } else { line.x_for_index(f.head()) }; let room = b.size.width - px(2.0); let scroll = if x - f.scroll > room { x - room } else { f.scroll.min(x) };
        let quad = |a: Pixels, z: Pixels, c: Hsla| fill(Bounds::from_corners(point(b.left() + a - scroll, b.top()), point(b.left() + z - scroll, b.bottom())), c);
        let sel = (!f.sel.is_empty() && !empty).then(|| quad(line.x_for_index(f.sel.start), line.x_for_index(f.sel.end), rgba(0xe8843855).into())); let cursor = f.sel.is_empty().then(|| quad(x, x + px(1.5), style.color)); (line, scroll, sel, cursor)
    }
    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), p: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        let focus = self.0.read(cx).focus.clone(); window.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx); let on = focus.is_focused(window);
        window.with_content_mask(Some(ContentMask { bounds: b, ..Default::default() }), |window| {
            if on && let Some(s) = p.2.take() { window.paint_quad(s); }
            let _ = p.0.paint(point(b.left() - p.1, b.top()), window.line_height(), TextAlign::Left, None, window, cx);
            if on && let Some(c) = p.3.take() { window.paint_quad(c); }
        });
        let (line, scroll) = (p.0.clone(), p.1); self.0.update(cx, |f, _| { f.line = Some(line); f.scroll = scroll; f.bounds = Some(b); });
    }
}
impl Render for Field {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.focus.is_focused(window); let edge: Hsla = if self.bad { rgb(0xe5603a) } else if on { rgb(0xfa9549) } else { rgba(0xffffff17) }.into();
        div().key_context("Field").track_focus(&self.focus).cursor(CursorStyle::IBeam).w_full().px(px(9.0)).py(px(5.0)).bg(rgb(if self.bad { 0x3a1d14 } else { 0x101114 })).border_1().border_color(edge).rounded(px(8.0)).line_height(px(20.0))
            .on_action(cx.listener(|f, _: &Backspace, _, cx| { if f.sel.is_empty() { let a = f.before(f.head()); f.stretch(a, cx); } f.marked = None; f.put(None, "", cx); }))
            .on_action(cx.listener(|f, _: &Delete, _, cx| { if f.sel.is_empty() { let a = f.after(f.head()); f.stretch(a, cx); } f.marked = None; f.put(None, "", cx); }))
            .on_action(cx.listener(|f, _: &Left, _, cx| { let a = if f.sel.is_empty() { f.before(f.head()) } else { f.sel.start }; f.go(a, cx); }))
            .on_action(cx.listener(|f, _: &Right, _, cx| { let a = if f.sel.is_empty() { f.after(f.head()) } else { f.sel.end }; f.go(a, cx); }))
            .on_action(cx.listener(|f, _: &SelectLeft, _, cx| { let a = f.before(f.head()); f.stretch(a, cx); })).on_action(cx.listener(|f, _: &SelectRight, _, cx| { let a = f.after(f.head()); f.stretch(a, cx); }))
            .on_action(cx.listener(|f, _: &SelectAll, _, cx| { f.sel = 0..f.text.len(); f.back = false; cx.notify(); })).on_action(cx.listener(|f, _: &Home, _, cx| f.go(0, cx))).on_action(cx.listener(|f, _: &End, _, cx| { let n = f.text.len(); f.go(n, cx); }))
            .on_action(cx.listener(|f, _: &Paste, _, cx| { if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) { f.put(None, t.trim(), cx); } })).on_action(cx.listener(|f, _: &Copy, _, cx| { f.copy(cx); })).on_action(cx.listener(|f, _: &Cut, _, cx| { if f.copy(cx) { f.put(None, "", cx); } }))
            .on_action(cx.listener(|f, _: &Up, _, cx| f.step(true, cx))).on_action(cx.listener(|f, _: &Down, _, cx| f.step(false, cx))).on_action(cx.listener(|_, _: &Enter, _, cx| cx.emit(Event::Done)))
            .on_mouse_down(MouseButton::Left, cx.listener(|f, e: &MouseDownEvent, w, cx| { if f.sort != Sort::Text && !f.focus.is_focused(w) { return f.all(cx); } if e.click_count > 1 { f.sel = 0..f.text.len(); f.back = false; return cx.notify(); } f.dragging = true; let a = f.at(e.position); if e.modifiers.shift { f.stretch(a, cx) } else { f.go(a, cx) } }))
            .on_mouse_up(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false)).on_mouse_up_out(MouseButton::Left, cx.listener(|f, _, _, _| f.dragging = false))
            .on_mouse_move(cx.listener(|f, e: &MouseMoveEvent, _, cx| if f.dragging { let a = f.at(e.position); f.stretch(a, cx); }))
            .child(Line(cx.entity()))
    }
}
