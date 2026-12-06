pub struct Game {
    seats: Vec<u8>,
}

impl Game {
    pub fn new() -> Game {
        Game { seats: Vec::new() }
    }

    pub fn seat_copy(&self, seat: u8) -> u8 {
        let n = seat;
        n
    }
}

pub fn free_helper() {}
