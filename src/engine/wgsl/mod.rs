//! WGSL eszközök, amelyek nem függnek a GPU-tól: előfeldolgozó és elemző (reflexió, diagnosztika).
//! A shader linter (`wgslint`) és az engine ugyanezt használja.

pub mod analyze;
pub mod preprocess;
