pub fn closed() {}
pub fn write(_a: u64, n: usize, _nb: bool) -> Result<usize, i32> { Ok(n) }
pub fn poll(_w: Option<(usize, u64)>) -> u32 { 4 }
