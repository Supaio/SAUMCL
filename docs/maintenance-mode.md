# 校服维护与客户端安装

玩家和维护人员使用同一个 SAUMCL。一次 Microsoft 正版登录同时用于 SAUMCL 和 Minecraft Java 版。维护人员登录后，在「账户 → 绑定维护 Key」粘贴 Key 或导入 `.saumclkey` 文件。之后在本机选中该账号会自动恢复维护权限。

## 已确定的授权规则

- 只有项目所有者持有签发私钥。每个 Key 包含目标 Minecraft 正版账号的 UUID，其他账号导入该文件时会被拒绝。
- 绑定账号后的 Key 长期有效，适用于校服升级、整合包更新和人员交接。换电脑时用同一账号登录，再导入原 Key。
- Key 的签名在本机校验。每次启动后首次使用维护权限，以及 Microsoft 登录凭据更新后，需要联网确认账号，已有的 Microsoft 登录通常会自动完成验证。
- 「解绑本机 Key」删除当前账号在这台电脑的绑定。重新导入对应 Key 即可恢复。
- 公钥清单支持追加。增加新签名公钥时保留旧项，不覆盖或自动删除旧项。
- 维护 Key 用于解锁本机工具。发布给玩家还需要所有者把对应的发布编号加入云端名单。维护人员和玩家都无需注册 GitLab 或 Cloudflare。

## 本机草稿与预览

「设置 → 校服维护」包含校服配置、整合包、公告与状态、预览与发布四栏。「保存并预览」只在本机保存草稿并更新启动页，不会公开配置。普通玩家可在服务器磁贴或公告横幅点击「一键进入校服」。

## 整合包与追加模组（本地预览）

1. 在「设置 → 校服维护 → 整合包」选择 CurseForge 或 Modrinth 的具体版本，也可读取下载直链或本地 ZIP / MRPACK。读取后核对游戏版本、加载器和整合包版本。
2. 「整合包自带」列出识别到的客户端模组。仅有编号的 CurseForge 导出包会显示项目和文件编号，安装时仍需取得全部必需文件。可在「校服追加」中从 Modrinth 选择对应游戏版本和加载器的模组，或选择本地 JAR。追加项可单独移除，依赖和不同文件名之间的兼容性需维护人员核实。
3. 保持「维护中」，按需开启「维护期间开放预下载」，点击「保存并预览」。从启动页的服务器磁贴或公告详情打开模组清单，可按名称或文件名搜索。预下载完成后不会启动游戏。
4. 本地文件保存在本机缓存中，清理缓存后可能需要重新选择。含本地文件的整合包只能预览，公告和服务器状态仍可单独发布。仅修改追加模组的文件名或内容也会创建独立实例，已校验的基础包可复用。

新版清单使用可选的 `client` 字段。启用线上发布前需同步更新发布服务和玩家端，旧客户端无法识别追加模组。旧版未携带清单的配置仍可读取。

### 本地模拟托管

维护人员选中本地整合包或追加本地 JAR 后，整合包页会出现「本地模拟托管」。此流程始终标记「未发布」，不会保存草稿、修改玩家配置或连接托管平台。

1. 点击「检查文件」，核对文件列表、大小和校验值。演练沿用整合包 8 GiB、单个追加模组 256 MiB 的限制，单批本地文件总量上限为 8 GiB，同时预留托管和验证副本所需的磁盘空间。
2. 点击「模拟托管」，启动器在本机缓存中按维护账号隔离文件。所有本地文件通过校验后生成模拟配置，重复操作时复用已验证的副本。修改草稿后要重新检查。
3. 点击「演练安装」。启动器校验托管副本，在临时目录用玩家端的导入逻辑解包并装入本地追加模组，检查游戏版本、加载器和模组文件名冲突。结果会列出仍待联网获取的文件。失败时清理本次临时副本，保留上次成功记录。若托管副本损坏，可点击「重新模拟托管」再试。

模拟数据保存在下载缓存的 `campus/hosting-preview` 下。模拟配置无法通过正常发布入口发布。

### 校服整合包分发约定

- 玩家可公开下载，上传和发布仍限获授权的维护人员。校外人员也能通过转发的链接获取公开文件。使用公开存储时，上传成功即可能被下载，更新校服配置才会向玩家推荐该版本。
- 优先使用 Modrinth [`.mrpack` 格式](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack)。尽量通过清单引用原站的指定版本和校验值，仅随包附带必要配置和允许再分发的文件。上传前检查覆盖目录，排除账号、密钥、日志和个人存档。仍兼容现有 ZIP。
- 首选校服配置项目 `clmc-config` 的 [GitLab 通用包仓库](https://docs.gitlab.com/user/packages/generic_packages/)。计划由现有 Worker 核验维护权限、代为上传，玩家从公开包地址直接下载。包仓库写入凭据只保存在 Worker，限该项目使用。当前 Worker 仅支持发布配置，尚未启用文件上传。
- GitLab.com 的[通用包单文件上限](https://docs.gitlab.com/user/gitlab_com/#package-registry-limits)为 5 GB。经 [Cloudflare 免费方案](https://developers.cloudflare.com/workers/platform/limits/#request-and-response-limits)转发时，单次请求体上限为 100 MB。上线前需用校内网络实测匿名下载和校验。模拟托管的容量限制不代表线上额度。

## 一键进入校服

填写整合包下载地址与版本后，点击「一键进入校服」会检查本周目客户端，首次自动下载、校验、安装客户端、加载器和缺少的 Java，完成后启动游戏并连接校服。现代版本沿用 `--quickPlayMultiplayer`（[官方参数说明](https://feedback.minecraft.net/hc/en-us/articles/16499677456781-Minecraft-Java-Edition-1-20-Trails-Tales)），旧版沿用 `--server` / `--port`，无需再点击多人游戏或预先保存服务器。

- 按维护配置筛选 Minecraft 版本、加载器及已填写的加载器 / 整合包版本。加载器「无」对应原版；Forge 支持现有 Forge、LegacyForge 与 Cleanroom 实例。版本号按实例元数据精确匹配；未填写的版本字段不作限制。这不代替模组文件一致性检查。
- 优先使用本机记住的校服实例，其次使用符合条件的当前所选实例；只有一个符合条件时自动选中。多个候选且尚未选定时，在校服行选择一次，之后记住。实例删除或校服地址、当前周目、客户端版本要求变更后重新匹配。
- 支持 CurseForge 客户端 ZIP、Modrinth `.mrpack` 和 MultiMC 客户端 ZIP（包括现有 GTNH 现代 Java 兼容流程）。下载网页、网盘分享页面和服务端压缩包不能直接作为客户端。Modrinth 按[官方格式](https://support.modrinth.com/en/articles/8802351-modrinth-modpack-format-mrpack)应用 `client-overrides` 并排除仅适用于服务端的文件。
- 维护页可读取本地整合包的 Minecraft / 加载器信息与 SHA-256。填写校验值后，客户端必须匹配才继续；URL 更换但哈希相同时复用已安装版本。哈希留空时按整合包版本和下载地址判断，维护人员每次修改内容须递增整合包版本。
- 在「整合包 → 校服追加 → 添加模组」中切换 Modrinth 和 CurseForge，按当前 Minecraft 版本和加载器选择文件。CurseForge 仅列出索引提供公开下载地址和校验值的兼容版本。首次使用该来源前，先更新发布服务和玩家启动器。旧发布服务会拒绝混合清单，旧版玩家端可能继续显示缓存的配置。仅用 Modrinth 的旧清单可继续使用。
- 更新整合包、游戏或加载器版本、下载地址、校验值或模组清单时，需要通过「整合包完整性检查」。检查会下载并校验所需文件，可中途取消。结果仅对当前账号和同一组文件及版本有效，10 分钟后过期。只改公告、服务器状态、显示名称或预下载开关不会触发文件检查。
- 检查覆盖文件可用性、归档、校验值和配置匹配。开服前仍需在独立实例中测试模组依赖、兼容性和进服。
- 新周目、客户端要求、整合包版本或哈希变更，会建立 `SAUMCL-CLMC-…` 独立实例；不覆盖或删除旧实例、旧存档、模组与配置。仅在新实例未提供时复制旧实例的 `options.txt`、`optionsof.txt`、`servers.dat`，不自动迁移存档或混合新旧模组 / 配置。只改 IP、端口或公告不重装客户端。
- 安装期间显示进度，依赖下载可在下载任务页面暂停和继续。关闭准备窗口会取消，失败或取消均不进入启动流程。未完成的受管实例隐藏，失败时只清理该次创建的目录，保留旧实例与下载缓存以供重试。最终启动前重新读取校服配置，客户端配置变更则停止并提示重试。
- 开服前先填写本次周目、整合包版本和下载直链，核对游戏版本、加载器和 SHA-256，保持「维护中」，周目状态选择「自动」或「进行中」。服务器地址可稍后填写。点「保存并预览」可在本机试用，点「发布给玩家」后玩家才能看到。
- 维护期间已配置整合包和版本且开放预下载时，服务器磁贴和已有公告横幅显示「预下载整合包」。玩家点击后安装，完成后显示「整合包已就绪」。下载途中开服也不会自动启动游戏。明确标记周目已结束会关闭预下载。
- 怀疑追加模组损坏时，点击服务器磁贴的刷新按钮重新校验。若再次显示「预下载整合包」，点击重试即可。校验通过的缓存文件可复用，原实例和存档保留。
- 开服时填写服务器地址并解除维护，保留同一周目和客户端配置。玩家点击「一键进入校服」会复用已安装的整合包。仅更改服务器地址或公告无需重装。
- 地址为空、维护中、当前周目已结束、下载地址已填但整合包版本缺失或牛数量超过启动限制时，不能直接进服。没有填写下载地址时仍支持选择现有兼容实例。单次离线探测失败仍可尝试连接。
- 账户校验、Java 选择与文件检查沿用普通启动流程；尚未登录时仍需完成登录。成功发起启动时自动清空牛。

当前未配置真实校服地址，暂不能完成实际校服联机验证；维护人员填写地址并应用到本机预览后即可使用。

## 启动页服务器列表

- 校服固定为第一项，即使尚未填写地址也保留，显示下一周目 20。
- 服务器与日历磁贴均可拖动标题栏移动，拖动右边、下边和右下角调整大小；松开后记住本机位置和尺寸。拖动时其他磁贴保持原位，松手后就近避让；缩放遇到邻近磁贴或屏幕边界时停止。窗口变小时在可见区域内调整尺寸，内容确实放不下时在磁贴内部滚动，为游戏启动按钮留出空间；恢复大窗口时沿用保存的布局。操作及后续磁贴规范见 [启动页磁贴](home-tiles.md)，独立于已停用的扩展插件。
- 其他服务器通过现有服务读取各实例的 `servers.dat`；不改写游戏文件。
- 相同地址合并为一行，保留所有来源实例供选择。裸域名与显式的 `:25565` 不合并，因为裸域名可能使用不同端口的 SRV 记录。
- 每分钟及页面重新可见时刷新，可手动刷新。连接时显式使用所选来源实例，沿用现有启动流程及放牛时的启动限制。
- 未填地址不计离线时间。自动模式下，首次失败记为离线；超过 48 小时且本次仍检测失败时，显示「当前周目已结束」。重新连通会重置计时，地址或周目变化会开始新记录。
- 维护人员可以显式标记进行中或已结束，优先于自动判断。

统一离线起始时间 `offlineSince` 为带时区的 ISO 时间。它由维护人员填写并发布后，各玩家可依据同一时间判断；未填写时使用各设备本机观察记录，跨重启保留。若本机在该时间之后实际探测到在线，旧的离线起始时间不再用于本次故障。该规则是用户选定的显示规则，不等同于持续运行的服务器监测。

## 首次接入校服发布服务

由 Supaio 管理独立的 [CLMC-Config 配置项目](https://gitlab.com/Supaio/clmc-config) 和一个 Cloudflare Worker。维护人员在 SAUMCL 内预览和确认发布。玩家仍匿名读取 GitLab 的静态配置，日常刷新不调用 Worker。

### 所有者一次性设置

1. 在配置项目 `90838392` 的 `main` 分支放置 [public/campus-server.json](../public/campus-server.json)，沿用初始的维护状态和空白地址。确认退出登录后也能打开[玩家读取地址](https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcampus-server.json/raw?ref=main)。保留分支保护，无需给维护人员仓库写权限。
2. 用 [Workers 控制台](https://dash.cloudflare.com/) 创建名为 `clmc-publisher` 的 Worker，部署 [worker.mjs](../scripts/maintenance/relay/worker.mjs) 的完整内容。也可在 `scripts/maintenance/relay` 目录使用 Wrangler 和随附的 `wrangler.jsonc` 部署。可先使用 [Workers 免费档](https://developers.cloudflare.com/workers/platform/limits/)和 [workers.dev 地址](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/)，无需自己的服务器或域名。上线前请在维护人员所在网络测试可达性。
3. 在 GitLab [个人访问令牌设置](https://gitlab.com/-/user_settings/personal_access_tokens) 选择 [Fine-grained token](https://docs.gitlab.com/auth/tokens/fine_grained_access_tokens/)，仅选择 `Supaio/clmc-config`，授予 [Repository 的 Update 权限](https://docs.gitlab.com/auth/tokens/fine_grained_access_tokens_rest/#repository)。该权限按项目生效，Worker 再将写入限制到上述文件。设置有效期并在到期前轮换。不要使用源码仓库令牌或向维护人员发放令牌。
4. 在 Worker 的生产环境「Settings → Variables and Secrets」中将 `GITLAB_TOKEN` 保存为[秘密（Secret）](https://developers.cloudflare.com/workers/configuration/secrets/)，将 `PUBLISHER_IDS` 保存为文本（Text）。名单仅填写核对过的发布编号，用换行或英文逗号分隔，不能填维护 Key。保存并部署。名单为空时拒绝所有发布。后续在控制台直接编辑名单，项目的 [`keep_vars`](https://developers.cloudflare.com/workers/wrangler/configuration/) 设置会在 Wrangler 部署时保留控制台变量。不要在聊天、代码、命令行参数、公开配置或日志中粘贴凭据。
5. 把 Worker 的完整 HTTPS 发布地址（路径为 `/publish`，不带查询参数）填入 [campus-publisher.json](../public/campus-publisher.json) 的 `relayUrl`，保留项目编号，重新构建并验证。该文件内只有公开信息。地址留空时发布按钮禁用，玩家继续读取[旧配置](https://gitlab.com/Supaio/saumcl/-/raw/main/public/campus-server.json)。旧客户端不会自动改用新项目，切换前请安排升级。

### 开通和撤销发布权限

签发工具会在生成个人 Key 后显示发布编号。已有授权无需重签。所有者可在本机用自己签发时保留的原始授权文件核对编号：

```powershell
node scripts/maintenance/keys.js publisher-id "F:\SAUMCL-owner\maintainer.saumclkey"
```

维护人员可在「设置 → 校服维护 → 复制发布编号」复制同一编号。所有者核对后才将其加入 `PUBLISHER_IDS`，不要仅凭来路不明的编号授权。不要让对方在聊天里发送 Key。移除某一编号并保存部署即可停止它后续的发布权限，其他人的权限和所有本地草稿不受影响。换电脑并导入同一 Key 时编号不变，重新签发则会生成新编号。

SAUMCL 在本机验证 Microsoft 正版角色、签发人和账号绑定。Rust 后端从该个人授权派生独立的发布签名密钥，只有公开验签信息、短时签名、配置和版本信息发送至 Worker。Worker 核对发布编号、签名、时间（允许两分钟误差）、目标项目、配置格式与线上文件版本。云端验证的是所授权 Key 的持有证明，没有再次向 Microsoft 查询登录状态。持有 Key 原文的人可能脱离启动器签名，因此请像保护密码一样保管它。若泄漏，立即从名单移除对应编号并重新签发。仅在启动器解绑无法撤销云端权限。

## 维护人员日常发布

1. 选择绑定个人 Key 的 Microsoft 账号，进入「设置 → 校服维护」。首次使用时请让 Supaio 核对发布编号并开通权限。
2. 多人轮值时先点「读取线上配置」，核对后选择「填入编辑区」。它会替换尚未保存的编辑内容，不影响已保存的草稿和本机预览。
3. 点「发布给玩家」，在有差异的项目中勾选「公告」「服务器状态」或「整合包更新」，可多选。服务器状态包括校服名称、地址、维护开关、周目和离线时间。整合包更新包括游戏和加载器版本、整合包、模组清单及预下载开关。紧急停服时可只勾选公告和服务器状态，玩家沿用线上整合包。
4. 核对选中项目的差异，按需完成文件检查，再点「确认发布」。未选项保留线上值。若其他人已更新配置，重新点「发布给玩家」核对最新差异。发布成功后会退出校服预览并刷新磁贴和公告。发布全部改动时自动保存本机草稿。只发布部分改动时保留编辑区和原有本机草稿，需要保存未完成的工作时点「保存并预览」。
5. 通过「读取线上配置」复核发布结果。玩家端在前台每分钟检查，恢复联网、返回前台或手动刷新时也会更新。发布失败时按提示联系 Supaio。

Indev 19.3 在用户明确要求上传前只在本地开发与验证，不推送源码、标签、配置、构建产物或远端草稿。

各账号的授权保存在应用数据目录的 `maintenance/authorizations/<UUID>.saumclkey`。维护草稿保存在 `maintenance/campus-draft.json`。两者均不包含 GitLab 凭据。

## 本机签发工具

工具使用 Node.js 自带的加密模块及项目既有的 Rust 签名验证依赖，无需部署在线验证接口。只把签名公钥嵌入启动器，私钥由所有者保管。口令仅通过不回显的交互式终端输入，不使用命令参数、环境变量或日志传递。

以下路径均为示例。私钥和签发出的授权文件必须保存在 SAUMCL 专案之外；工具会检查路径，并拒绝覆盖已有文件。

### 首次初始化（仅项目所有者）

```powershell
node scripts/maintenance/keys.js init --dir "F:\SAUMCL-owner"
```

按提示设置保护口令后，在该目录保存加密私钥 `maintenance-private.pem` 和公钥 `maintenance-public.pem`。只有公钥会追加至 `src-tauri/assets/maintenance/trusted-keys.json`。

重新建置启动器，才能验证由该私钥签发的 Key。未初始化时，公钥清单为空，维护入口显示未配置，默认拒绝解锁。专案不带演示 Key 或可用于正式授权的测试私钥。

不要在每次更新或人员交接时重新初始化。保管好已有的加密私钥和口令，以便持续签发；后续启动器版本保留对应公钥即可继续验证旧授权。

### 为维护人员签发

请维护人员在「账户」页选中正确的 Microsoft 正版账号，点击「复制 UUID」并把 UUID 发给项目所有者。

```powershell
node scripts/maintenance/keys.js issue --private-key "F:\SAUMCL-owner\maintenance-private.pem" --name "维护人员名称" --uuid "<Minecraft UUID>" --out "F:\SAUMCL-owner\maintainer.saumclkey"
```

把生成的 `.saumclkey` 文件交给该账号的维护人员。私钥和口令由项目所有者保管。旧版未写入 UUID 的 Key 需要用同一签发私钥重新签发一次。

## 验证

```powershell
node --test scripts/qa/maintenance-key-regressions.mjs scripts/qa/campus-relay-regressions.mjs scripts/qa/campus-announcement-regressions.mjs scripts/qa/home-server-regressions.mjs
cargo test --manifest-path src-tauri/Cargo.toml --locked --test maintenance_regressions
cargo test --manifest-path src-tauri/Cargo.toml --locked --test campus_regressions
```

测试使用临时签名材料，覆盖长期授权、错误用途、篡改签名、追加公钥、不同账号导入、重启后验证、解除本机绑定和未授权时拒绝草稿操作。云函数测试使用模拟仓库，覆盖未授权、撤权、篡改、过期、目标替换、并发冲突和重复发布，不会连接真实 GitLab。

实现参考：[jsonwebtoken 验证配置](https://docs.rs/jsonwebtoken/10.3.0/jsonwebtoken/struct.Validation.html)、[Node.js 签名模块](https://nodejs.org/api/crypto.html)。
