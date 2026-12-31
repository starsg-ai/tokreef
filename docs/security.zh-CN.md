# 安全部署

[English](security.md) · [私下报告安全问题](../SECURITY.zh-CN.md)

## 初始化和恢复

首次部署使用空库。网关核对记录的结构版本，不会自动升级已有数据库。必需表或唯一索引缺失、被改动时，网关拒绝启动。普通查询索引异常只记日志。可用 `doctor` 命令检查。不要手工修改版本记录。请将一致性数据库备份、主密钥目录和配置分别保护。在隔离环境恢复，核对备份之后的撤销、停用、角色和账单差异再开放流量。

使用独立服务账号。Unix 配置与秘密文件权限设为 0600 或 0400，数据与密钥目录为 0700。禁止符号链接。首次生成的管理密码在 config.toml 中。首次登录后请改密，初始账号改密时会清空文件中的引导密码。已有账号由数据库管理。空引导密码无法初始化空库。

容器采用非特权用户。请把 TOKREEF_UID 和 TOKREEF_GID 设为挂载目录所属的数字用户和组。原生安装默认监听回环地址，Compose 仅发布本机端口。容器内部网络不要与不可信服务共享。对外访问须使用保留 Host 的可信 HTTPS 反向代理。

## 部署参数

| 参数 | 用途 |
|---|---|
| TOKREEF_CONTAINER | 镜像内置值为 `1`，首次生成配置时使用 `/data/tokreef.db` 并在容器内监听 `0.0.0.0`。原生部署请留空。已有配置文件优先。 |
| TOKREEF_PUBLIC_ORIGIN | 管理端精确 HTTPS 来源，含非标准端口，不带末尾斜杠。本机使用 localhost 或回环 IP 的 HTTP 开发环境可留空 |
| TOKREEF_TRUSTED_PROXY_IPS | 可注入已验证身份的直接 TCP 对端 IP 列表，逗号分隔。默认禁用请求头登录。入口先清除客户端提交的身份头再注入真实身份 |
| TOKREEF_MODEL_ORIGINS | 私网、HTTP 模型服务逐项配置可信来源。公网 HTTPS 默认可用。明文 HTTP 限隔离开发网络 |
| TOKREEF_SSO_ORIGINS | 允许交换身份的精确来源，HTTPS 也需填写。默认不放行，与模型例外独立 |
| TOKREEF_PROXY_ORIGINS | 允许浏览器跨域调用模型代理的来源列表，默认空。后台与员工门户使用同源请求 |
| TOKREEF_METRICS_TOKEN_SHA256 | 独立高熵监控令牌的 SHA-256 十六进制摘要。采集端使用原令牌作为 Bearer 凭据。仅在受控网络采集，不配置则关闭 |
| TOKREEF_UPSTREAM_KEY_FILE、TOKREEF_CLAUDE_KEY_FILE、TOKREEF_JWT_SECRET_FILE | 可选只读秘密文件绝对路径。容器需单独挂载并明确传入变量。轮换后重启。JWT 签名材料至少 32 个随机字节。切换后核对并清理 TOML 中的历史副本 |
| TOKREEF_EMPLOYEE_RPM、TOKREEF_EMPLOYEE_INFLIGHT、TOKREEF_MAX_INFLIGHT | 单个员工滚动一分钟调用次数、员工并发、实例总并发，默认分别为 60、4、64。流式响应在结束或客户端断开时释放名额 |
| TOKREEF_MAX_BODY_MB | 单个模型请求的大小上限，单位 MB，默认 32，最大 1024，超出返回 413。请求体保存在内存中，请按该值乘以 TOKREEF_MAX_INFLIGHT 预留内存。反向代理的请求体上限也要相应调高 |
| TOKREEF_FORWARD_CLIENT_ID | 设为 1 时，上游可以区分具体员工，说明见下文 |
| TOKREEF_KEY_DIR、TOKREEF_KEY_VERSION、TOKREEF_SSO_CALLER_SHA256 | [员工主密钥目录、编号与可信服务调用凭据摘要](employee-keys.zh-CN.md) |

模型上游会收到请求正文、X-Request-ID，以及客户端自带的会话标识 X-Claude-Code-Session-Id、X-Session-Id 和 Session-Id。Claude 请求还会带上 anthropic-version 和客户端自带的 anthropic-beta。员工密钥不会发送给上游。设置 TOKREEF_FORWARD_CLIENT_ID=1 后，还会发送 X-Client-Id（员工密钥的 MD5）和客户端自带的 X-Session-Token。X-Client-Id 在密钥轮换前保持不变，上游可据此关联同一员工的全部请求。

例外来源按协议、主机和端口填写，多个值用逗号分隔。出站请求检查连接目标及解析结果，禁用自动跳转和环境代理。SSO 只转发身份提供方必要的请求头。登录、退出和回调地址应指向可信站点。

## 登录与操作确认

浏览器用 HttpOnly Cookie `tokreef_session` 保存会话标识。写操作需携带与会话绑定的 `X-TokReef-CSRF` 请求头，并通过来源校验。会话最长为 8 小时，配置有效期更短时按较短值执行。管理员空闲 30 分钟过期。重启或淘汰后重新登录。改密、停用和重新启用会使旧管理员会话与令牌失效。员工凭据使用独立版本。

同源外部登录页调用 POST /admin/v1/auth/login，设置 X-TokReef-Session 为 handoff，成功后导航到 /auth/callback。`tokreef_handoff` Cookie 中的交接票据在 60 秒内只能使用一次。语言偏好保存在 `tokreef_lang` 中。不要把令牌存入浏览器本地存储。

脚本可独立使用 Bearer 登录，不要混用浏览器 Cookie。更改系统配置、重启、管理审计账号、修改品牌资源前，使用当前超级管理员凭据调用 POST /admin/v1/auth/confirm，JSON 中提供 password、method（大写）和 path（完整请求路径）。60 秒内在对应操作的 X-TokReef-Proof 请求头中提交返回的 proof。每次操作单独确认。内置页面自动引导。

## 日志和预算

请求日志默认关闭。临时调试可能在 15 分钟内采集敏感正文，关闭后已有日志按保留策略清理。控制下载文件、日志和数据库备份权限。品牌图片支持 PNG、JPEG、WebP，最大 1 MiB、2048 × 2048 像素，统一重新编码为 PNG。用量导出请缩小到 10000 行以内。

反蒸馏审核用于发现和劝阻滥用，可能漏判或误判，不能作为严格的安全边界。即使开启拦截，也要保留访问控制和模型权限校验。

**升级前请核对执行策略。** 如果已有配置包含 `[review]` 但未写 `enforcement`，本版本会使用观察模式。依赖拦截的部署请在启动前明确设置 `enforcement = "enforce"`。填写非法值时配置加载失败。

两种脱敏策略都会在试判、主审和备用审核的文本副本中遮盖可识别的 TokReef 会话凭据，包括单独赋值的 `tokreef_session`、`tokreef_handoff` 和请求头 `X-TokReef-Proof`、`X-TokReef-CSRF` 的值。业务模型仍会收到原文，提交提示词前请先移除敏感内容。

AI 审核默认采用隐私优先策略。识别到的口令、配置值和命令行凭据会在送审副本中遮盖，字段本身不触发拒绝。隐藏的风险只保留类别提示，可能丢失上下文。审核优先会保留行首普通 `password:` 或 `密码：` 标签后的长正文，主审和备用服务可能收到长口令及长句中的短密码。仅在确认接收方、数据范围和留存策略后启用。自然语言标签与 YAML 等格式可能相同，不能保证识别所有密钥。试判使用当前表单的策略，保存后才改变业务流量的审核行为。大约 64 KiB 以上的输入在受限的阻塞线程池中处理，最多同时运行 4 个扫描任务。该处理仍在业务转发前完成，不能替代客户端的秘密清理。

### 过载处理

代理 POST 请求在认证前使用独立名额池，容量与 TOKREEF_MAX_INFLIGHT 相同，满时立即拒绝。认证通过后仍执行全局和员工限制。所有要转发的模型请求在登记前按到达顺序排队，包括关闭保护、本地规则、缓存命中、观察和拦截路径。已放行的请求受实例并发上限约束，最多 8 个同时进入登记流程，实例上限低于 8 时取较小值。多出的请求可在入口等待。结算名额、登记名额和数据库写入接手共用 **100 毫秒** 等待预算，超时返回 503。已接手的数据库写入、权限查询、审核及上游推理另行计时。

Compose 默认留出 60 秒停机宽限期。先停止新流量，网关最多等待 30 秒排空业务请求，再等待后台观察并写入统计。若自定义审核时限较长，请将宽限期设为大于业务排空、最长审核和统计刷盘所需的总时间。强制终止可能丢失未刷盘统计。

| 响应 | 建议处理 |
|---|---|
| 429 rate_limited | 员工频率、员工并发或全局并发受限，按 Retry-After 等待。 |
| 429 quota_exceeded | 先检查预算。 |
| 503 gateway_busy 且 error.forwarded 为 false | 本次未转发。按 Retry-After 等待至少一秒，加入随机退避并限制重试次数，避免 SDK 与反向代理重复重试。 |
| 503 policy_unavailable | 检查数据库、权限和价格，不能把所有 503 都归为过载。 |
| 422 settlement_pending 或流式中断 | 先核对登记和上游账单，禁止对未知结果盲目重试。 |

通过员工限制的尝试计入分钟窗口，即使后续因登记排队超时被拒也不会退还次数。转发前拒绝不产生上游费用。已经转发的调用继续按原规则结算和核对。名额在单个实例内生效，并发在途请求仍可能超支。

通过受保护的监控接口查看 tokreef_admission_waiters、tokreef_admission_oldest_wait_seconds、tokreef_proxy_busy_total、tokreef_proxy_limited_total 和 tokreef_dispatched_inflight。结合 tokreef_registration_slot_wait_seconds、tokreef_dispatch_queue_seconds、tokreef_registration_write_seconds（独立登记批次）、tokreef_settlement_writer_wait_seconds 和 tokreef_settlement_commit_seconds 排查等待。tokreef_proxy_headers_seconds 截止到响应头就绪，tokreef_proxy_body_lifetime_seconds 包括客户端慢读。结合登记表核对 tokreef_registration_abandoned_total 和 tokreef_settlement_review_total。成功吞吐、拒绝量与客户端迟发应分开统计。

### 排查结算延迟

定时读取受保护的监控接口，在同一时间窗口核对主机存储延迟、CPU 限流、压测端实际发送时刻和成功、限流、繁忙请求数。

| 指标 | 计时范围 |
|---|---|
| tokreef_settlement_writer_wait_seconds | 等待应用写锁 |
| tokreef_settlement_write_seconds | 持有应用写锁，包含下列数据库操作 |
| tokreef_settlement_pool_wait_seconds | 获取数据库连接 |
| tokreef_settlement_begin_seconds | 开启立即写事务，包含允许的锁重试 |
| tokreef_settlement_statements_seconds | 核销登记、扣减额度和写入用量，截止到尝试附带新登记之前 |
| tokreef_shared_registration_seconds | 取出非空登记批次并在保存点中处理 |
| tokreef_settlement_commit_seconds | 等待数据库驱动返回事务提交结果 |
| tokreef_settlement_post_commit_seconds | 驱动返回后的处理，包含可能的成功复核及通知 |
| tokreef_settlement_commit_errors_total | 结果复核前驱动报告的提交错误次数 |

原提交计时包含通知耗时，现已拆分。提交时间仍可能包含 WAL 检查点和任务调度，不能直接等同于物理磁盘同步耗时。独立登记批次查看 tokreef_registration_write_seconds。嵌套耗时和各阶段分位数均不能直接相加。驱动报错不能证明扣款失败，先按内部请求编号核对。

各连接首次读取磁盘库后再核验日志模式，保留 WAL 和 FULL 同步。存储对照和中断试验只用隔离副本。WAL 文件大小不能表示未回写页数。被动检查点也可能写磁盘，不要为了采集统计在每次请求中触发。正式部署使用本地持久存储，按目标部署条件实测。

## 监控边界

网关仅在启动时读取 `TOKREEF_METRICS_TOKEN_SHA256`。未设置、空值或格式错误时不安装 Prometheus 记录器，访问管理端 `/metrics` 返回 404。配置项须为 64 个小写十六进制字符。变更后重启。无效值只记录一次警告，不输出原值。采集器应通过 HTTPS 使用原始监控令牌，错误或缺失的令牌返回 404。

- 请求计数和耗时总和在进程内累计，重启后重新计数。用量、预算和每日审核统计独立于监控开关。
- 耗时在记录时直接分桶，无需运行采集器来清空逐笔样本。进程内分位数保留当前和前两个 20 秒时间段，实际覆盖约 40 至 60 秒。长时间停采后，累计计数与总和保留，已过期样本不参与当前分位数。窗口为空时分位数返回 0。
- `tokreef_review_round_seconds{quantile="0.95"}` 仍可直接读取。每个二倍范围划分为 32 个桶，分位数为近似值。小于 1 微秒和大于约 4,295 秒的值落入边界桶。不要跨实例平均分位数。
- 每进程按首次出现顺序保留至多 256 个不同的模型标签，单个标签最多 128 个 UTF-8 字节。空值、超长、超额及保留名 `__other__` 合并到 `__other__`。重启后重新选择。模型相关的计数器明细最多 4,096 组，超限合并到对应指标族的保留组合。耗时最多 320 条，模型延迟与内部耗时分开预留。模型配置、员工授权、账单和 CSV 保留原始业务维度。
- `tokreef_metrics_merged_total` 计入被合并的监控注册操作，`tokreef_metrics_dropped_total` 计入未保留的监控注册操作。它们不是失败请求数。若持续增加，请检查模型命名、标签数量和新埋点。
- 每次只生成一份快照。重叠请求可以复用 1 秒内的快照，没有可用快照时返回 503 和 `Retry-After: 1`。输出上限为 4 MiB，超限返回 503，不发送截断文本。监控过载不重试业务请求，不改变预算扣款。
