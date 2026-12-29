//! Rules that find the part number of a stacked file, such as "Film cd1" or "Film part 2".

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::pattern::compile;

#[derive(Debug)]
pub struct StackRule {
    pub regex: Regex,
    pub numerical: bool,
}

pub static VIDEO_FILE_STACKING_RULES: LazyLock<Vec<StackRule>> = LazyLock::new(|| {
    vec![
        StackRule {
            regex: compile(
                r"^(?<filename>.*?)(?:(?<=[\]\)\}])|[ _.-]+)[\(\[]?(?<parttype>cd|dvd|part|pt|dis[ck])[ _.-]*(?<number>[0-9]+)[\)\]]?(?:\.[^.]+)?$",
            ),
            numerical: true,
        },
        StackRule {
            regex: compile(
                r"^(?<filename>.*?)(?:(?<=[\]\)\}])|[ _.-]+)[\(\[]?(?<parttype>cd|dvd|part|pt|dis[ck])[ _.-]*(?<number>[a-d])[\)\]]?(?:\.[^.]+)?$",
            ),
            numerical: false,
        },
    ]
});
