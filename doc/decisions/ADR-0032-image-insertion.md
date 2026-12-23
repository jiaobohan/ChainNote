# ADR-0032：图片插入入口与位图剪贴板（P23）

| 项目 | 内容 |
| --- | --- |
| 状态 | accepted |
| 日期 | 2026-12-23 |
| 关联 | [P23 图片插入入口与位图剪贴板](../milestones/P23-image-insert.md)、[已知限制](../known-limitations.md)、[使用指南](../user-guide.md)、[ADR-0023](ADR-0023-inline-images.md) |

## 背景

P7 第二阶段已支持从系统文件管理器复制图片文件后在 Wysiwyg 或 Source 粘贴，统一复制到文档同目录的 `assets/` 并生成独立图片行。但用户仍需先打开文件管理器并复制文件，未保存的 `Untitled` 文档会直接报“请先保存文档”，截图工具写入剪贴板的位图也无法识别，右键“插入”菜单没有图片入口。需要在不引入远程资源、WebView、文件监视或新图片处理流程的前提下补全插入体验。

## 决策

1. **统一图片写入管线**：`app::image_paste` 新增 `ImageSource::{File, Bytes}` 与 `paste_image_sources`，作为图片校验、命名、写入与 Markdown 转义的唯一实现。文件源继续复用 `file_service::copy_file_to_new` 逐字节复制；字节源（剪贴板位图编码后的 PNG）通过新增的 `file_service::write_bytes_to_new` 以 `create_new` 写入，从不覆盖已有文件。所有源在第一次写盘前完成校验，失败时回滚本次新建的资产与空 `assets/` 目录。原有 `paste_images` 保留为文件源的薄包装。
2. **显式插入入口**：右键菜单“插入”新增“图片…”项，使用 `Icons.image`；`app::platform::file_dialog::pick_images` 提供多选图片文件对话框，复用与打开对话框相同的图片扩展名过滤器。桥接层在打开原生对话框前先校验光标/选区是否可插入；只读块与表格单元格沿用既有拒绝提示，不打开对话框。选中一个或多个文件后与粘贴图片共用同一 `insert_image_sources` 管线、独立段落隔离与一次撤销行为。
3. **未保存文档先走另存为**：插入图片或粘贴图片（文件与位图）时若活动文档没有路径，桥接层复用正常“另存为”流程（`save_as_current` 的共享实现，带可注入路径选择器便于测试），保存成功并完成路径/布局/最近文件同步后继续插入；用户取消、文件冲突或保存失败时不写入 `assets/`、不修改 Markdown。不新增 `PendingAction` 变体，避免把一次性图片数据混入控制器状态机。
4. **位图剪贴板**：启用 `arboard` 的 `image-data` 特性；`app::platform::clipboard::read_image_from` 从同一剪贴板句柄读取 RGBA8 位图并校验尺寸/字节长度，`None`（纯文本/纯文件）与错误保持区分，并提供注入读取器的测试入口。`app::image_paste::encode_png_rgba` 校验像素上限（32 MP）与 RGBA 长度后编码 PNG；`clipboard_image_name` 用 UTC 时间生成 `image-YYYYMMDD-HHMMSS.png`（同一秒重名由统一命名逻辑追加 `-2`/`-3`），编码后仍受 16 MB 编码大小限制。PNG 编码不需要新增依赖，`image` 显式启用 `png` 特性。
5. **粘贴优先级与边界**：`Ctrl+V` 顺序固定为“系统文件列表中的图片文件 → 剪贴板位图 → 文本”。位图读取失败且没有文本可粘贴时显示类型化错误；有文本时回退文本。位图与文件图片共用 16 MB / 32 MP 限制、只读块/表格单元格拒绝、未保存文档另存为流程、`assets/` 命名与独立段落插入。Wysiwyg 与 Source 均可用；不读取远程 URL、`data:`/`file:`、UNC 或设备路径，不实现拖放、可配置资产目录、截图编辑或撤销清理资产。
6. **职责与唯一实现**：`app::image_paste` 负责图片输入校验、PNG 编码、文件命名、Markdown 映射与失败回滚；`app::file_service` 负责创建新文件的实际写入；`app::platform::clipboard` 负责系统位图读取；`app::platform::file_dialog` 负责多选图片对话框；`ui_bridge` 负责目标校验、未保存保存流程与把源插入文档；Slint 只增加图标、菜单项、回调和文案。

## 备选方案

| 方案 | 拒绝原因 |
| --- | --- |
| 位图先写临时文件再复用旧文件粘贴路径 | 会产生临时文件清理与命名竞态，仍要新增字节写入；直接在内存编码 PNG 并复用统一管线更简单 |
| 让 `arboard` 保存图片到用户目录或直接粘贴原始 DIB | 违反本地优先与固定 `assets/` 规则，跨平台格式不一致，且绕过统一校验/回滚 |
| 未保存文档直接拒绝或写入绝对临时路径 | 拒绝与现有粘贴一致但无法完成“截图后直接粘贴”的常见流程；临时路径不受文档管理且可能失效 |
| 扩展 `PendingAction` 携带图片数据 | 控制器状态机只存可复制的小型动作；图片字节/路径会把一次性 UI 请求变成可持久/可复制的控制器状态 |
| 插入图片也使用整页 Markdown 重建 | 现有粘贴管线已复用 `isolate_block` + `insert_text`，保持独立段落与一次撤销即可，无需新编辑路径 |
| 新增日期时间 crate 生成文件名 | 只为 UTC 文件名增加依赖不划算；局部 civil-from-days 算法很小且可用单元测试固定结果 |
| 顺手支持拖放与可配置 `assets/` 目录 | 外部拖放依赖平台/Slint 后端验证，配置涉及设置与路径兼容；拆为后续候选，避免扩大本路标范围 |

## 后果

- 用户可在编辑区右键“插入 → 图片…”多选本地图片插入，也可在未保存文档中直接插入或粘贴图片：先保存文档再继续，取消/失败不产生 `assets/` 或 Markdown 变更。
- 截图或位图剪贴板在 Wysiwyg/Source 中 `Ctrl+V` 会编码为 PNG 并插入 `assets/image-YYYYMMDD-HHMMSS.png`；同一秒多次粘贴自动追加 `-2`/`-3`，一次撤销只恢复 Markdown（已复制/写入的资产仍保留，属于既有边界）。
- 图片插入仍受只读块、表格单元格、单文件 16 MB、解码后 32 MP、固定 `assets/` 目录与本地路径安全规则约束；不支持拖放、远程图片、可配置资产目录与撤销清理资产。
- 新文案进入 `src/app/i18n.rs` 与 `translations/zh_CN/LC_MESSAGES/chainnote.po`；`arboard` 启用 `image-data` 依赖现有 `image` crate，不引入新运行时服务或后台 I/O。
