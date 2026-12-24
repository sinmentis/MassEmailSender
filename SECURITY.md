# Security

Please do not describe a security problem in a public issue. Use **Report a vulnerability** on the [Security tab](https://github.com/sinmentis/MassEmailSender/security/advisories/new) instead.

Only the latest version on `main` receives fixes. Version 2 (Python) stores passwords in plain text in `sender.json` and does not check TLS certificates. Please stop using it, and change passwords that were stored there if others could read the file.

The program has automated tests and its dependencies were scanned for known problems. It has not had an independent security audit or penetration test.
