#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BeforeLaunchCleanup {
    pub cache: bool,
    pub cookies: bool,
    pub history: bool,
}

impl BeforeLaunchCleanup {
    pub fn enabled(self) -> bool {
        self.cache || self.cookies || self.history
    }
}
