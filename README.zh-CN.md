# MassEmailSender：开源邮件群发工具，支持个性化邮件合并

[![CI](https://github.com/sinmentis/MassEmailSender/actions/workflows/ci.yml/badge.svg)](https://github.com/sinmentis/MassEmailSender/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[English](README.md) | **简体中文**

MassEmailSender 是一款免费的桌面邮件群发软件，用你自己的 QQ 邮箱、163、Gmail 等 SMTP 账号，把个性化邮件逐封发给名单上的每个人。收件人互相看不到对方。名单、邮件和密码都留在你的电脑上。程序使用 Rust、Tauri 和 Svelte 编写，面向 Windows、macOS 和 Linux。

![邮件群发编辑界面：左边是带占位符的邮件，右边是某位收件人看到的样子](docs/images/editor-zh.png)

> **当前状态**：3.0 是全新重写的版本。目前只在本地邮件服务器上做过自动测试，还没有用真实邮箱发过信，也没有在 Windows 和 macOS 上实际使用过。请先给自己发测试邮件，再从小名单开始。

## 功能

- **邮件合并**：导入 CSV、TSV、TXT、JSON 名单，`{{name}}` 或任意一列会按收件人填入；`{{name|朋友}}` 在缺少姓名时使用“朋友”。
- **HTML 与纯文本邮件**，支持附件和逐人预览，也可以打开 `.eml` 文件。
- **断点续发**：断网或中途关闭后，接着发给剩下的人。无法确定是否送达时，只有你同意才会重发。
- **多账号接力**：前一个用完 24 小时额度或无法登录时换下一个。
- **每位收件人都有结果**：谁已发送、哪个地址为什么失败，都可以查看和导出。
- **退订标头、勿扰名单和发送前检查**。
- **数据留在本地**：没有我们的服务器，没有追踪像素；密码存在系统钥匙串，与邮件服务器的连接必须加密。
- **查找公开地址**：通过 hunter.io 或对方官网。许多国家（包括新西兰）禁止向这样收集来的地址发送未经同意的商业邮件。
- 简体中文和英文，浅色和深色。

![群发完成后的结果：已发送和失败的数量](docs/images/result-zh.png)

## 安装

3.0 还没有发布安装包，需要自行构建。请先安装 [Rust](https://rustup.rs)、Node.js 22 或更高版本，以及 [Tauri 需要的系统组件](https://tauri.app/start/prerequisites/)：

```sh
git clone https://github.com/sinmentis/MassEmailSender.git
cd MassEmailSender
npm ci
npm run build
```

安装包会出现在 `target/release/bundle`。它没有数字签名，首次启动时 Windows 和 macOS 会给出警告。

## 如何用 QQ 邮箱、163 或 Gmail 群发邮件

1. **添加发件账号**。QQ 和 163 需要“授权码”，Gmail、iCloud、Yahoo 需要“应用专用密码”，都不是平时的登录密码。
2. **新建任务并导入名单**。格式见 [`examples`](examples)。CSV 需要有一列叫 `email`（或“邮箱”），其他列都可以用作占位符。
3. **写邮件**，纯文本或 HTML 都可以，也可以打开 `.eml` 文件，并逐个预览。
4. **给自己发一封测试**，看过检查结果后开始发送。

## 常见问题

### 每天最多能群发多少封？

由邮箱服务商决定，例如个人 Gmail 大约每天 500 封。程序会统计每个账号最近 24 小时的发送量，到达你设置的上限就停止。自动填入的上限只是初始值，请以服务商的规定为准。

### 收件人能看到其他人的地址吗？

不能。每个人收到的都是单独一封，只写着自己的地址，没有共用的收件人、抄送或密送。

### 支持 Outlook.com 或 Hotmail 吗？

不支持个人的 Outlook.com、Hotmail 和 Live 账号，它们已不允许这类程序用密码登录。其他支持 TLS 或 STARTTLS 并用密码登录的 SMTP 服务器都可以手动填写。

### 会不会进垃圾箱？

任何程序都无法保证不会。请只发给愿意收到的人，写明退订方式，并保持发送间隔。各国对商业邮件的法律不同，需要由你自己遵守。

### 原来的 Python 版本呢？

2.x 用 Python 编写，仍保留在[历史记录](https://github.com/sinmentis/MassEmailSender/tree/b718b89dfcf18ca8d7f2515689bc242e2313a885)中。旧名单和 `sender.json` 可以导入。导入后请删除 `sender.json`，里面有明文密码。重写原因见[审计报告](docs/AUDIT_REPORT.md)。

## 数据存放位置

| | |
| --- | --- |
| Windows | `%APPDATA%\com.sinmentis.massemailsender` |
| macOS | `~/Library/Application Support/com.sinmentis.massemailsender` |
| Linux | `~/.local/share/com.sinmentis.massemailsender` |

密码和 hunter.io 密钥存放在系统钥匙串中，不在这个文件夹里。没有钥匙串服务的 Linux 系统只保留到程序关闭。可以用环境变量 `MES_DATA_DIR` 指定其他文件夹。

## 开发与贡献

命令、测试和目录结构见 [README.md](README.md#development)。欢迎提交问题和改进，见 [CONTRIBUTING.md](CONTRIBUTING.md)。安全问题见 [SECURITY.md](SECURITY.md)。

## 许可

MIT，见 [LICENSE](LICENSE)。
