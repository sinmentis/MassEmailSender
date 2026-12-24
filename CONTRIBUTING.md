# Contributing

Bug reports, ideas and pull requests are welcome, in English or Chinese. 欢迎用中文提交问题和改进。

- **Reporting a bug:** say what you did, what happened and which system you use. Remove real addresses and passwords from anything you attach.
- **Changing code:** the [development section](README.md#development) lists the commands. Run the checks in its table before opening a pull request.
- **Changing how messages are sent:** add a test to `crates/core/tests/sending.rs`. The test mail server in `support/mod.rs` can refuse, delay and hang up on demand. Whatever goes wrong, nobody who may have received a message may be sent it again without being asked for.
- **Changing text in the interface:** `ui/src/lib/messages.ts` holds both languages. Please update both.

For security problems see [SECURITY.md](SECURITY.md).
