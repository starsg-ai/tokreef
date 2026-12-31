# TokReef Changelog / 更新日志

## 1.0.0 (Unreleased / 尚未发布)

### English

- Disable Prometheus collection when the endpoint is off. Use bounded duration summaries and label budgets when enabled. Add an opt-in glibc launcher for native Linux.
- Self-host a single SQLite gateway with an embedded English and Chinese console. Route compatible Chat Completions, Responses, Embeddings and Claude Messages calls.
- Assign direct and departmental budgets, expiring top-ups and model access. Give auditors read-only access to usage and reconciliation.
- Issue employee keys with the `sk-tr-` prefix. Encrypt keys with a separately stored local master key. Revocation takes effect at the next authentication check.
- Record dispatches before forwarding. Commit normal usage and debits together and surface uncertain calls for manual reconciliation.
- Start with local rules in observation mode. AI review is optional and defaults to privacy-first masking.

Start with a new database. Back up the database, configuration and master keys separately. See the [deployment guide](docs/deployment.md).

### 中文

- 关闭 Prometheus 入口时停止采集。启用时限制耗时统计与标签的内存占用。原生 Linux 新增可选的 glibc 启动脚本。
- 单实例 SQLite 网关内嵌中英文控制台，支持兼容的 Chat Completions、Responses、Embeddings 和 Claude Messages 请求。
- 支持个人直发、部门预算、限时加油包和模型授权。审计员可只读核对用量和结算结果。
- 员工密钥以 `sk-tr-` 开头，使用独立保存的本地主密钥加密。撤销后下一次鉴权即生效。
- 转发前先登记，正常用量和扣款在同一事务内提交。结果不确定的调用进入人工核对。
- 默认使用本地规则和观察模式。可选 AI 审核，默认隐私优先。

首次部署请使用新数据库。数据库、配置和主密钥须分别备份，详见[部署指南](docs/deployment.zh-CN.md)。
