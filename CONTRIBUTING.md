# Contributing to MediaDownload

Thank you for considering contributing to **MediaDownload**!

## Ground Rules & Compliance

Before opening an issue or pull request, please keep the following principles in mind:

1. **No DRM Circumvention or Paywall Bypass**: Pull requests that add DRM decryption (Widevine, PlayReady, FairPlay, etc.) or paywall circumvention will not be accepted.
2. **No Hardcoded Secrets or API Keys**: Never commit Telegram `api_id` / `api_hash`, X cookies, tokens, or personal session files.
3. **License Hygiene**: Keep core Rust/TypeScript/Go code compatible with the **MIT License**. Do not embed AGPL/GPL source code into the core binary; external CLI tools remain cleanly separated via process boundaries.

## Reporting Bugs

When filing a bug report on [GitHub Issues](https://github.com/victorjiax/media-download/issues):
- Use **Settings → Export Sanitized Diagnostic Log** (which automatically redacts cookies, tokens, proxy passwords, and phone numbers) and attach relevant excerpts.
- Specify your Windows version (e.g., Windows 11 24H2), MediaDownload build type (Installer / Portable Light / Full Offline), and engine versions.

## Development Checks

Before submitting a Pull Request, please verify all three stacks pass cleanly:

```bash
npm run typecheck && npm run build
(cd sidecars/tg-engine && go test -v ./...)
(cd src-tauri && cargo test)
```
