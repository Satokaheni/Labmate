pub trait Shape {
    fn area(&self) -> f64;
}

pub enum Color {
    Red,
}

pub const LIMIT: usize = 3;

pub type Id = u32;

struct Circle;

impl Shape for Circle {
    fn area(&self) -> f64 {
        3.0
    }
}

mod inner {
    pub fn deep() {}

    pub struct Thing;
}
