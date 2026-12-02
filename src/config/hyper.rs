use laravel::config::Section;

#[derive(Clone, Section)]
pub struct Hyper {
    #[env("HYPER_DATA_DIR", default = "data")]
    pub data_dir: String,

    #[env("HYPER_PLUGINS_DIR", default = "data/plugins")]
    pub plugins_dir: String,

    #[env("HYPER_LOG_FILE", default = "data/logs/hyper.jsonl")]
    pub log_file: String,

    /// 仅用于 doctor 展示；协议是否启用由各协议插件自己决定。
    #[env("HYPER_DEFAULT_PROTOCOL", default = "")]
    pub default_protocol: String,

    #[env("HYPER_SATORI_ENDPOINT")]
    pub satori_endpoint: Option<String>,

    #[env("HYPER_SATORI_TOKEN")]
    pub satori_token: Option<String>,

    #[env("HYPER_AUTOSTART", default = "1")]
    pub autostart: String,

    #[env("HYPER_GITHUB_TOKEN")]
    pub github_token: Option<String>,

    /// 机器人主人（QQ/openid），逗号分隔；用于命令权限判断。
    #[env("HYPER_OWNERS", default = "")]
    pub owners: String,
}

impl Hyper {
    pub fn owner_ids(&self) -> Vec<String> {
        self.owners
            .split(',')
            .map(str::trim)
            .filter(|owner| !owner.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn autostart_enabled(&self) -> bool {
        !matches!(self.autostart.as_str(), "0" | "false" | "off" | "no")
    }
}
