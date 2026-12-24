# MassEmailSender

[English](README.md)

把一封邮件分别发给许多人的桌面程序，支持 Windows、macOS 和 Linux。
收件人互相看不到对方，也不会因为中途断网而收到两次。

![邮件编辑](docs/images/message.png)

## 功能

- **个性化内容**：`{{name}}` 或名单里的任意一列会按收件人填入；`{{name|朋友}}` 在缺少姓名时使用“朋友”。
- **中断后可继续**：暂停、断网或程序崩溃后，可以接着发给剩下的人。无法确定是否送达时会标为“未确认”，只有你同意才会重发。
- **多个账号**：按顺序使用，前一个用完 24 小时额度或无法登录时换下一个。
- **勿扰名单**、退订标头、发送前检查，以及给自己发测试邮件。
- **导入**：名单支持 CSV、TSV、TXT、JSON，邮件支持 `.eml`。旧版的名单和 `sender.json` 仍可使用。
- **查找公开地址**：通过 hunter.io 或对方官网。许多国家（包括新西兰）禁止向这样收集来的地址发送未经同意的商业邮件，请确认你有联系对方的理由。
- 简体中文和英文，浅色和深色。

## 使用方法

1. **添加发件账号**。Gmail、iCloud、Yahoo 需要“应用专用密码”，QQ 和 163 需要“授权码”，都不是平时的登录密码。Outlook.com、Hotmail、Live 已不允许这类程序用密码登录，无法使用。
2. **新建任务**并导入收件人。格式见 [`examples`](examples)。CSV 需要有一列叫 `email`（或“邮箱”），其他列都可以用作占位符。
3. **写邮件**，纯文本或 HTML 都可以，也可以打开 `.eml` 文件。预览会显示每位收件人看到的样子。
4. **给自己发一封测试**，看过检查结果后开始发送。

程序自动填入的每日上限是保守的初始值，请以邮箱服务商的规定为准。

### 数据存放位置

| | |
| --- | --- |
| Windows | `%APPDATA%\com.sinmentis.massemailsender` |
| macOS | `~/Library/Application Support/com.sinmentis.massemailsender` |
| Linux | `~/.local/share/com.sinmentis.massemailsender` |

密码和 hunter.io 密钥存放在系统钥匙串中，不在这个文件夹里。没有钥匙串服务的 Linux 系统只保留到程序关闭。可以用环境变量 `MES_DATA_DIR` 指定其他文件夹。

### 注意事项

- 安装包没有数字签名，首次启动时 Windows 和 macOS 会给出警告。
- 发送过程中关闭窗口会先询问。在 macOS 上用 Cmd+Q 退出可能不会询问，但之后都可以继续发送。
- 用过旧版的话，在“发件账号”里导入旧的 `sender.json`，然后删除该文件：里面有明文密码。

## 开发

命令、测试和目录结构见 [README.md](README.md#development)。审计报告和实施报告在 [`docs`](docs)。

## 许可

MIT，见 [LICENSE](LICENSE)。
