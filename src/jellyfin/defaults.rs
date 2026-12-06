//! Defaults of request fields that serde cannot take as a literal, so the spec declares them:
//! `#[serde(default = "defaults::size::<102_400>")]`. A zero, `false` or empty default is `#[serde(default)]`.

pub const fn yes() -> bool {
    true
}

pub const fn int<const N: i32>() -> i32 {
    N
}

pub const fn uint<const N: u32>() -> u32 {
    N
}

pub const fn long<const N: i64>() -> i64 {
    N
}

pub const fn size<const N: usize>() -> usize {
    N
}
