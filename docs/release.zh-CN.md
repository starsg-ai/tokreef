# 发布检查

[English](release.md) · [贡献指南](../CONTRIBUTING.md)

## 准备候选版本

1. 暂存前核对提交作者、提交者及签署信息。使用获准公开的仓库本地身份。逐项检查暂存文件，尤其是配置、日志、截图和测试产物。不要把私有仓库历史带入公开版本。
2. 核对 Cargo 和 npm 版本、两份锁文件、镜像标签、Compose、Kubernetes 示例、中英文 README 和更新日志。发布前保持未发布标记。控制台从 web/package.json 读取版本。
3. 根据依赖变化核对许可汇编。除程序检查的包名和版本外，还须复核许可文本和声明。不得复用旧版 SBOM。已发布迁移保持不变，后续迁移按顺序新增。
4. 使用 Python 3.11 以上、Node.js 22、Rust 1.97 和 Docker Compose 2.24.4 以上版本。使用干净的源码副本和隔离环境，移除真实上游凭据后，在仓库根目录执行以下命令。

~~~sh
python3 scripts/check-release.py
(cd web && npm ci --ignore-scripts --no-audit --no-fund && npm run build)
cargo build --locked
cargo test --locked -- --test-threads=4
(cd web && npx --no-install playwright install chromium && npm run e2e)
docker compose config --quiet
docker compose build
bash scripts/smoke-image.sh
~~~

容器测试使用临时数据和密钥目录，随机绑定本地回环端口，重启后执行 doctor。使用非 root 用户和本地 Docker 引擎运行。仅测试脚本使用 Compose 的 !override 标签，网关日常启动无需该覆盖配置。

原生 Linux x86_64 包应使用 GNU 目标构建并在最低支持的 glibc 环境复验。保留 scripts/run-native.sh 的可执行权限。分别检查直接启动和脚本启动，记录 glibc 版本与分配器参数。

## 自动检查

[CI 工作流](../.github/workflows/ci.yml) 在拉取请求、推送到 main 和手动触发时运行。仓库内容权限只读。手动触发时额外生成 Linux AMD64 镜像归档和 SHA-256 校验文件，供审阅的产物保留 7 天。工作流不会创建标签、公开发行版或推送镜像。

## 正式发布前

- 用临时数据验证最终 Linux AMD64 和 ARM64 镜像的启动、正常退出、主密钥恢复、升级和中断调用核对。
- 更新依赖和镜像安全检查结果，从实际候选版本生成 SBOM。核对校验和，分发时包括 LICENSE、NOTICE、THIRD_PARTY_NOTICES.md、TRADEMARKS.md 和 licenses/。
- 使用获准的测试账号和模拟数据联调真实服务，注明已验证的协议。公布吞吐量前记录测试条件、延迟和错误率。
- 核对双语文档、链接、截图、安全联系邮箱和更新日志。确认升级路径、备份方式及已知限制。正式发布由维护者另行决定。
