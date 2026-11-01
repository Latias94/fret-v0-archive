use fret_core::{Point, Px, Rect, Size};

fn main() {
    let point = Point::new(Px(3.0), Px(4.0));
    let bounds = Rect::new(Point::default(), Size::new(Px(5.0), Px(5.0)));
    assert!(bounds.contains(point));
    assert!(!bounds.contains(Point::new(Px(5.0), Px(4.0))));
    println!("PACKAGED_FRET_CORE {} {}", point.x.0, point.y.0);
}
