# 翻译资源

- 源语言：英文（`.slint` 的 `@tr("...")` 和 Rust 的 `app::i18n::tr/trf` 源串）。
- 目标语言：简体中文，目录名 `zh_CN`；英文是源语言，不需要 `.po`。
- Slint 构建时通过 `slint-build` 把 `.po` 编译进二进制，不提交 `.mo`。
- gettext domain 为 `chainnote`，路径固定为
  `translations/<lang>/LC_MESSAGES/chainnote.po`。

应用启动时按设置选择 `system` / `zh_CN` / `en`。语言切换保存在 `config.json`，
重启后生效。当前只提供简体中文和英文；新增语言时创建
`translations/<lang>/LC_MESSAGES/chainnote.po`，并在
`src/app/i18n.rs` 的 `Language`/`ResolvedLanguage` 中加入对应分支。

## 更新模板

```bash
slint-tr-extractor --no-default-translation-context \
  -o translations/chainnote.pot ui/*.slint
```

当前 `.po` 使用无 context 的 `msgid`；需要区分同词不同义时，再在 `@tr` 中写
context，并同步使用 `msgctxt`。

## 检查

```bash
cargo test --test i18n_catalog
```

该测试检查：

- 每个 `.slint` 的 `@tr` 源串都有 `zh_CN` 翻译；
- `.po` 没有空翻译；
- `.slint` 和 `src/app`/`src/ui_bridge` 没有绕过翻译的中文字面量
  （CJK 度量探针与 `i18n.rs` 目录除外）。
