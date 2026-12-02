//! 内置协议插件：编译进主程序，主程序以隐藏子命令 __protocol <id> 运行，
//! 仍然是独立进程（隔离 + 可热重载），但发布时不需要额外二进制。

mod milky;
mod onebot;
mod qqbot;
mod satori;

pub async fn run(id: &str) {
    match id {
        "satori" => satori::run().await,
        "onebot" => onebot::run().await,
        "milky" => milky::run().await,
        "qqbot" => qqbot::run().await,
        other => eprintln!("unknown builtin protocol: {other}"),
    }
}
