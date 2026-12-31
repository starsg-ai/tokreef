# 部署 TokReef

[English](deployment.md) · [安全部署](security.zh-CN.md) · [主密钥运维](employee-keys.zh-CN.md)

同一 SQLite 数据库只允许运行一个网关实例。使用支持文件锁和 WAL 同步的持久化存储。多个实例无法共享同一数据库。不同数据库的余额、会话和限流独立计算。

## 部署方式

| 方式 | 配置文件 | 数据库 | 主密钥目录 |
| --- | --- | --- | --- |
| [原生 Linux](../README.zh-CN.md#本地启动) | ./config.toml | ./data/tokreef.db | ~/.config/tokreef/keys |
| [Docker Compose](../README.zh-CN.md#docker-compose) 宿主机 | ./docker-data/config.toml | ./docker-data/tokreef.db | ./master-keys |
| 容器内 | /data/config.toml | /data/tokreef.db | /run/secrets/tokreef |

以上为新装默认值。程序优先读取 --config 指定的已有文件，否则依次检查 /data/config.toml、./config.toml 和 ./config/local.toml。运维命令须使用与服务相同的账号、环境和工作目录。

## 沿用已有部署

启动 `tokreef` 前先停旧服务，分别备份数据库、配置和主密钥。保留原工作目录和卷绑定，Compose 需核对宿主机目录。Kubernetes 部署请将示例中的两个 `claimName` 指向原有的存储声明。将 `database.path` 指向原数据库，`TOKREEF_KEY_DIR` 指向服务实际能访问的原密钥目录。容器内将原密钥挂载到 `/run/secrets/tokreef`，不要重新初始化。

网关只打开配置指定的数据库或上表中的默认文件。换目录时请明确设置 `database.path` 和 `TOKREEF_KEY_DIR`。已有数据库缺少配套主密钥时，先恢复密钥再启动。

## 配置与接入约定

| 用途 | 名称或示例 |
| --- | --- |
| 部署环境变量 | `TOKREEF_`，例如 `TOKREEF_KEY_DIR` 和 `TOKREEF_METRICS_TOKEN_SHA256` |
| 控制台与 SSO 请求头 | `X-TokReef-Session`、`X-TokReef-CSRF`、`X-TokReef-Proof`、`X-TokReef-Service-Token` |
| 浏览器 Cookie | `tokreef_session` 保存会话标识，`tokreef_handoff` 保存一次性交接票据 |
| 监控指标 | `tokreef_`，例如 `tokreef_proxy_requests_total` |
| 员工 API Key | 以 `sk-tr-` 开头，模型客户端使用完整密钥 |

反向代理应保留所需请求头。只允许可信后端设置服务令牌，详见[安全部署](security.zh-CN.md)。

## 原生 Linux

使用专用非特权账号。准备 Node.js 22、npm、Rust 1.97、C 编译工具链、pkg-config 和 OpenSSL 开发头文件。在仓库根目录执行以下命令。

~~~sh
(cd web && npm ci --ignore-scripts && npm run build)
cargo build --release --locked
./target/release/tokreef --version
~~~

长期运行时，把可执行文件复制到私有工作目录。通过 TOKREEF_KEY_DIR 指定与数据库分开保存的绝对路径。新装时可让网关自动创建密钥目录。若已预建空目录，请先单独运行一次 init-master-key。目录权限为 0700，密钥文件为 0600。每次启动使用相同的工作目录。

### 从源码启动

Linux x86_64 可使用 GNU 工具链。先用 `rustc -vV` 确认主机目标为 `x86_64-unknown-linux-gnu`，用 `getconf GNU_LIBC_VERSION` 确认系统库版本。上面的编译步骤完成后，从仓库根目录执行以下命令。

~~~sh
./scripts/run-native.sh
~~~

启动脚本优先使用仓库里的 target/release/tokreef。预编译归档解压后在归档根目录执行相同命令，脚本会找到根目录中的程序。配置路径和相对数据路径以调用者的工作目录为准，支持传入 `--config /absolute/path/config.toml`。首次启动请先确认没有自动选中的旧配置。

脚本仅在检测到 glibc 时为当前进程设置 `MALLOC_ARENA_MAX=2` 和 `MALLOC_TRIM_THRESHOLD_=131072`，保留操作员已有的非空设置。前者限制内存分配区数量，后者固定可回收顶部空间的缩减阈值为 128 KiB。参数不保证固定内存上限，更多并发线程可能增加分配竞争，请按自己的负载复测。

[实测条件和延迟对照](../BENCHMARK.zh-CN.md)

### 使用 systemd

[可选服务示例](../deploy/tokreef.service) 使用相同的启动参数。先创建 tokreef 非特权账号，安装可执行文件到 /opt/tokreef，确保 /var/lib/tokreef 为该账号可写的私有工作目录。以该账号在此目录完成首次初始化，设置 `TOKREEF_KEY_DIR=/etc/tokreef/keys` 并准备权限正确的密钥目录。首次运行不传 --config，生成配置后停止前台进程。确认配置文件位于 /var/lib/tokreef/config.toml 后，再按本机路径调整并启用服务。已有部署请先核对原数据、配置、密钥路径和服务账号，不覆盖原服务文件。

预编译的 Linux x86_64 GNU 归档在 glibc 2.28 上验证。自行编译的二进制可能依赖构建环境中更高版本的动态库，跨主机分发前请检查目标机兼容性。使用 Alpine 等 musl 系统时可选 Docker 或自行编译，不能套用 glibc 参数或假设有相同的内存表现。直接运行原二进制即可绕过启动脚本，不涉及数据迁移。

## Compose

按 [README 的首次启动步骤](../README.zh-CN.md#docker-compose) 使用非 root 用户部署。后续保持 UID 和 GID 一致。配置和数据库目录可写，独立的主密钥目录只读挂载。重启时不得替换原密钥。

~~~sh
export TOKREEF_UID="$(id -u)" TOKREEF_GID="$(id -g)"
docker compose config --quiet
docker compose ps
curl -fsS http://127.0.0.1:8080/health
curl -fsS http://127.0.0.1:8081/health
~~~

两个端口均应返回 OK。健康检查仅确认监听服务可用，模型接入需另行验证。打开 http://127.0.0.1:8081，用 admin 和配置中的 auth.init_admin_password 登录并改密。应用日志默认写入 docker-data/logs。不要在公开问题中粘贴配置文件或调试日志。

远程接入时限制管理端访问。可信反向代理应终止 HTTPS 并保留 Host，设置 TOKREEF_PUBLIC_ORIGIN。按[安全部署指南](security.zh-CN.md) 配置私有模型、浏览器及 SSO 的允许来源。未配置 TOKREEF_METRICS_TOKEN_SHA256 时监控接口关闭。

## Kubernetes 参考

[deploy/kubernetes.yaml](../deploy/kubernetes.yaml) 仅供单实例部署参考。镜像地址为占位符，使用前须替换为已经验证的镜像，并固定镜像摘要。

1. 在部署命名空间中预建两个存储声明。存储须支持 SQLite 文件锁。tokreef-data 需要可写的 data 子目录，tokreef-keys 需要私有的 keys 子目录。两者均由 UID 和 GID 10001 持有，权限为 0700。
2. 在受控环境中使用同一镜像和 UID 初始化一次密钥目录，或恢复全部原密钥版本。保留文件权限 0600。应用只读挂载密钥，禁止将密钥内容写进 YAML。
3. 使用单副本和 Recreate 策略。集群内部服务仅开放代理端口 8080。本机管理可从 Deployment 转发 8081 端口。生产使用前在测试集群验证调度、存储权限、网络策略和资源限制。
4. 升级时会短暂停机，迁移前必须停止写入。60 秒退出时间需覆盖请求排空、后台审核和最终刷盘。调长审核超时时请同步评估退出时间。

## 升级与恢复

关闭新流量，等待在途请求结束。分别备份数据库一致性快照、配置与全部主密钥版本，在隔离环境验证可恢复性。不要只复制正在运行的 SQLite 主文件。支持的升级路径应先构建新镜像，在新版本目录中使用原挂载执行以下命令。

~~~sh
docker compose stop
docker compose run --rm --no-deps tokreef /app/tokreef migrate
docker compose run --rm --no-deps tokreef /app/tokreef doctor
docker compose up -d --no-build
~~~

任一步失败立即停止。未知数据库结构需要单独迁移方案。恢复流量前核对备份后的角色变化、密钥撤销、余额及未完成调用。若要回退，须先核对新增写入，再恢复对应版本的数据库、配置、密钥和程序。
