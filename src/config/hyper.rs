use laravel::config::Section;

#[derive(Clone, Section)]
pub struct Hyper {
    #[env("HYPER_DATA_DIR", default = "runtime")]
    pub data_dir: String,

    #[env("HYPER_PLUGINS_DIR", default = "runtime/plugins")]
    pub plugins_dir: String,

    #[env("HYPER_LOG_FILE", default = "runtime/logs/hyper.jsonl")]
    pub log_file: String,

    #[env("HYPER_DEFAULT_PROTOCOL", default = "satori")]
    pub default_protocol: String,

    #[env("HYPER_SATORI_ENDPOINT")]
    pub satori_endpoint: Option<String>,

    #[env("HYPER_SATORI_TOKEN")]
    pub satori_token: Option<String>,

    #[env("HYPER_AUTOSTART", default = "1")]
    pub autostart: String,

    #[env("HYPER_GITHUB_TOKEN")]
    pub github_token: Option<String>,
}

impl Hyper {
    pub fn autostart_enabled(&self) -> bool {
        !matches!(self.autostart.as_str(), "0" | "false" | "off" | "no")
    }
}
