use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use sysu_net_client::Client;
use sysu_net_common::{format_duration, ConfigView, Status};

#[derive(Debug, Parser)]
#[command(name = "sysu-net", version, about = "中山大学有线网认证命令行")]
struct Cli {
    /// Talk to the system bus instead of the development session bus.
    #[arg(long, global = true)]
    system: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show the current authentication state.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Start authentication.
    Connect,
    /// Stop authentication.
    Disconnect,
    /// Save NetID and password, then connect.
    Login {
        #[arg(short, long)]
        username: Option<String>,
    },
    /// Alias for disconnect.
    Logout,
    /// Show saved configuration (password is never printed).
    Config {
        #[arg(long)]
        json: bool,
    },
    /// Update one or more saved settings.
    Set {
        #[arg(long)]
        username: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        auto_connect: Option<bool>,
        #[arg(long)]
        notify: Option<bool>,
        #[arg(long)]
        theme: Option<String>,
        /// Pin a wired interface by MAC or name, or pass `auto` to clear.
        #[arg(long)]
        iface: Option<String>,
    },
    /// List wired interfaces.
    Ifaces {
        #[arg(long)]
        json: bool,
    },
    /// Show the daemon log.
    Logs {
        #[arg(short = 'n', long, default_value_t = 60)]
        lines: u32,
    },
    /// Run the connectivity checklist.
    Diagnose {
        #[arg(long)]
        json: bool,
    },
    /// Check that the daemon is reachable.
    Ping,
    /// Ask the development daemon to exit.
    Quit,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let client = if cli.system {
        Client::system()
    } else {
        Client::auto()
    }?;

    match cli.command {
        Command::Status { json } => {
            let status = client.status()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                print_status(&status);
            }
        }
        Command::Connect => {
            client.connect()?;
            println!("已开始认证");
        }
        Command::Disconnect | Command::Logout => {
            client.disconnect()?;
            println!("已断开");
        }
        Command::Login { username } => {
            let username = match username {
                Some(v) => v,
                None => prompt("NetID: ")?,
            };
            let password = rpassword::prompt_password("密码: ")?;
            client.set_credentials(&username, &password)?;
            client.connect()?;
            println!("账号已保存，开始认证");
        }
        Command::Config { json } => {
            let config = client.config()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&config)?);
            } else {
                print_config(&config);
            }
        }
        Command::Set {
            username,
            password,
            auto_connect,
            notify,
            theme,
            iface,
        } => {
            let mut patch = serde_json::Map::new();
            if let Some(v) = auto_connect {
                patch.insert("auto_connect".into(), v.into());
            }
            if let Some(v) = notify {
                patch.insert("notify".into(), v.into());
            }
            if let Some(v) = theme {
                patch.insert("theme".into(), v.into());
            }
            if let Some(v) = iface {
                let val = if v.eq_ignore_ascii_case("auto") || v.trim().is_empty() {
                    serde_json::Value::Null
                } else {
                    serde_json::Value::String(v)
                };
                patch.insert("iface_id".into(), val);
            }
            if !patch.is_empty() {
                client.set_preferences(&serde_json::Value::Object(patch).to_string())?;
            }
            if username.is_some() || password.is_some() {
                let current = client.config()?;
                let final_user = username.unwrap_or(current.username);
                let final_pass = match password {
                    Some(v) => v,
                    None if current.has_password => String::new(),
                    None => rpassword::prompt_password("密码: ")?,
                };
                client.set_credentials(&final_user, &final_pass)?;
            }
            println!("设置已保存");
        }
        Command::Ifaces { json } => {
            let list = client.interfaces()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else if list.is_empty() {
                println!("没有发现有线网卡");
            } else {
                for i in list {
                    println!(
                        "{:<12} {:<18} {:<6} {}",
                        i.name,
                        i.id,
                        if i.carrier { "已插线" } else { "无信号" },
                        if i.wired { "有线" } else { "其他" }
                    );
                }
            }
        }
        Command::Logs { lines } => {
            let text = client.logs(lines)?;
            print!("{text}");
            if !text.ends_with('\n') {
                println!();
            }
        }
        Command::Diagnose { json } => {
            let report = client.diagnose()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                print!("{}", report.report);
            }
        }
        Command::Ping => {
            println!("{}", client.ping()?);
        }
        Command::Quit => {
            client.quit()?;
            println!("已请求退出");
        }
    }

    Ok(())
}

fn print_status(s: &Status) {
    println!("状态    {}", s.state_label());
    if let Some(name) = &s.iface_name {
        println!("网卡    {name}");
    }
    if let Some(ip) = &s.ipv4 {
        println!("IPv4    {ip}");
    }
    if let Some(ip) = &s.ipv6 {
        println!("IPv6    {ip}");
    }
    if s.uptime > 0 {
        println!("在线    {}", format_duration(s.uptime));
    }
    if let Some(age) = s.sam_age {
        println!("心跳    {age} 秒前");
    }
    if let Some(err) = &s.last_error {
        println!("错误    {err}");
    }
    println!("模式    {}", if s.mock { "模拟" } else { "真实" });
}

fn print_config(c: &ConfigView) {
    println!("NetID      {}", c.username);
    println!("密码       {}", if c.has_password { "已保存" } else { "未设置" });
    println!(
        "网卡       {}",
        c.iface_id.as_deref().unwrap_or("自动选择")
    );
    println!("自动认证   {}", if c.auto_connect { "开" } else { "关" });
    println!("桌面通知   {}", if c.notify { "开" } else { "关" });
    println!("主题       {}", c.theme);
}

fn prompt(label: &str) -> Result<String> {
    use std::io::Write;
    print!("{label}");
    std::io::stdout().flush().ok();
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .context("读取输入失败")?;
    Ok(line.trim().to_string())
}
