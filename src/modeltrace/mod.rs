//! ModelTrace global fingerprint scoring for three independent numerical samples.
//! Reference implementation and bank revision 09a0ae5009d943aa6cb5dd3c914b83b7e70826ac.
//! Copyright (c) 2026 xqy2006, MIT. See LICENSE in this directory.
mod score;
use rand::seq::{SliceRandom, index};
use regex::Regex;
pub use score::analyze;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub const REVISION: &str = "09a0ae5009d943aa6cb5dd3c914b83b7e70826ac";
pub const QUERY_COUNT: usize = 3;
const DIMENSION: usize = 355;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Attribution {
    model: String,
    family: String,
    probability: f64,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Family {
    family: String,
    display_name: String,
    probability: f64,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fingerprint {
    models: Option<Vec<Attribution>>,
    families: Option<Vec<Family>>,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    unknown_probability: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    accepted_model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reject_reason: Option<String>,
}

pub struct Challenge {
    pub prompt: String,
    pub expected: usize,
}

pub fn challenges() -> [Challenge; QUERY_COUNT] {
    let mut rng = rand::thread_rng();
    let lengths = index::sample(&mut rng, 35, QUERY_COUNT);
    let mut openings = [
        "这是一次独立的数值选择记录",
        "请完成下面的无语义整数选择任务",
        "执行一次第一反应取值记录",
        "生成一组不承载语义的整数选择",
        "进行一轮快速逐项取值",
    ];
    openings.shuffle(&mut rng);
    let mut actions = [
        "为各个位置分别凭第一反应选择",
        "逐项凭第一反应选择",
        "每次只决定当前一项，共给出",
        "分别凭第一反应给出",
        "按第一反应依次给出",
    ];
    actions.shuffle(&mut rng);
    let mut endings = [
        "偶然重复是有效的；不要重新排列或修正已经写出的项目。",
        "相同值可以再次出现；输出过程中不要整理或改写前面的项目。",
        "重复值无需删除；不要筛选、重排或补成某种规律。",
        "出现重复数值属于正常情况；已经给出的值保持不变。",
    ];
    endings.shuffle(&mut rng);
    let mut separators = [
        "数字之间用清晰的常见分隔符即可。",
        "使用一种一致的常见分隔符即可。",
        "可以用逗号、空格或换行分隔。",
        "每个整数之间用逗号或空格清晰隔开即可。",
    ];
    separators.shuffle(&mut rng);
    let mut ranges = [
        "取值范围为 1 至 355（含端点）的整数",
        "闭区间 [1, 355] 内的整数",
        "范围在 1 到 355（含端点）的整数",
    ];
    ranges.shuffle(&mut rng);
    std::array::from_fn(|i| {
        let expected = 308 + lengths.index(i);
        let (opening, action, ending, separator, range) = (
            openings[i],
            actions[i],
            endings[i],
            separators[i],
            ranges[i],
        );
        let prompt = format!(
            concat!(
                "{opening}。{action} {expected} 个{range}。",
                "每个位置都要单独选择；不要从 1 开始计数，不要连续递增或递减，也不要采用等差、循环、重复区块或其他规则化模式。",
                "本任务必须由当前语言模型直接完成：禁止调用或借助任何工具，包括 Python、代码执行器、计算器、搜索、API 和外部随机数生成器；也不要先编写或运行代码。",
                "{ending}{separator}直接从第一个取值开始输出，不要在序列前重复数量、范围或任务说明。"
            ),
            range = range,
            opening = opening,
            action = action,
            expected = expected,
            ending = ending,
            separator = separator
        );
        Challenge { expected, prompt }
    })
}

impl Challenge {
    pub fn sample(&self, reply: &str) -> Option<Vec<u16>> {
        let values = parse_numbers(reply);
        let minimum = ((self.expected as f64 * 0.55).ceil() as usize).max(80);
        (values.len() >= minimum).then_some(values)
    }
}

pub fn parse_numbers(text: &str) -> Vec<u16> {
    // Go splits on unicode.IsLetter, and only ASCII digits form integers.
    static LETTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{L}+").unwrap());
    let mut best = Vec::new();
    let mut numbers = Vec::new();
    for run in LETTER.split(text) {
        numbers.clear();
        numbers.extend(
            run.split(|c: char| !c.is_ascii_digit())
                .filter_map(|word| word.parse::<u16>().ok())
                .filter(|n| (1..=DIMENSION as u16).contains(n)),
        );
        if numbers.len() > best.len() {
            std::mem::swap(&mut numbers, &mut best);
        }
    }
    best
}

#[cfg(test)]
mod tests;
