# TokReef 架构

[English](architecture.md) · [部署指南](deployment.zh-CN.md)

一个 Rust 进程同时提供代理和管理后台，内嵌 React 静态资源。SQLite 保存持久化数据，Moka 提供进程内缓存，无需外部数据库、队列或缓存服务。

## 请求路径

| 入口 | 应用层 | 适配器 |
| --- | --- | --- |
| 代理鉴权 | application/identity.rs 每次按密钥摘要校验 | SQLite 联查有效密钥和员工 |
| 模型调用 | application/gateway.rs 检查模型权限和预算 | infrastructure/upstream/ 和 infrastructure/sqlite/gateway.rs |
| 结算 | application/settlement.rs 整理用量、费用和脱敏字段 | SQLite 记录用量并扣款 |
| 预算分配 | 管理员和部门负责人按权限调用 application/budget.rs | SQLite 额度服务及其写事务 |
| 管理 | interfaces/ 组装 HTTP 路由和各模块处理器 | 报表、审计、模型和身份存储 |
| 配置 | application/settings.rs 处理脱敏、凭据复用和热更新 | infrastructure/settings.rs 读写 TOML |

## 依赖和边界

1. 启动逻辑位于 bootstrap/。两个监听端口共享运行配置、连接池和缓存，后台任务每个进程只启动一次。
2. 协议处理位于 proxy/handler/ 和 infrastructure/upstream/。流式响应逐步转发，等待上游时不持有写事务。
3. 价格、预算周期、分配约束和扣款规则位于 domains/。用量和预算记录的金额单位为微美分，部分历史字段名仍以 _cents 结尾。
4. 存储接口位于 application/ports.rs、application/access.rs 和 application/gateway.rs。SQL、结构校验和事务锁由 SQLite 适配器负责。新逻辑优先使用注入的接口。
5. 代理和门户分别使用 GatewayState 与 PortalState。管理路由持有完整应用状态。
6. 配置响应使用掩码，日志不能包含密钥。仅原上游地址可复用已保存的密钥。

## 数据库版本

迁移位于 migrations/ 下对应引擎的目录，由 infrastructure/sqlite/migrate.rs 注册并编译进程序。_sqlx_migrations 保存版本和校验和。空库自动初始化。已有数据库必须具有正确的版本、必需表和唯一索引。普通索引差异记录警告。升级请离线执行 migrate。

模型 PATCH 接口支持单独修改输入价和输出价，单位为每百万 token 的分，允许零值。cache_prices 支持单独修改各项缓存价格。省略保留原值，显式 null 恢复回退价，空对象请求清空三项。

币种纠错仅适用于已停用、没有用量记录且没有进行中或待核对调用的模型。管理接口返回 `can_change_currency`，写入时会再次检查。PATCH 更改 `currency` 时必须同时传入新币种下的输入和输出价格，缺省的缓存价恢复默认规则。控制台提交价格时携带 `expected_currency`，若币种已变化则返回 409，整次修改不生效。

发布后的迁移不可改写。新增顺序编号迁移，同步注册并补充 tests/migrations.rs。

## 存储、凭据和缓存

SQLite 是当前唯一支持的存储引擎。infrastructure/storage.rs 负责选择引擎、取得实例锁并返回 Stores。新增后端时为该引擎实现存储接口和迁移目录，在组装处选择实现，避免在协议处理器中判断驱动。参考 infrastructure/sqlite/adapters.rs。

预算分配从读取、校验容量到写入必须保护同一资金来源。同来源基础额度按增量校验。扣款先看有效期，再看优先级及创建时间。SQLite 使用立即写事务。未来增加 MySQL 时需要单独验证锁、排序规则、迁移回滚及并发分配，并通过 tests/architecture.rs。

Credentials 校验员工与密钥状态，KeyProtector 处理版本和加解密。代理正常鉴权不解密密钥。门户每次请求校验账号版本。详见[员工密钥管理](employee-keys.zh-CN.md)。

模型启用状态和价格分别使用 Moka 缓存，默认均为 600 秒、最多 1000 条。替换时实现 application::cache::Cache 并组装为 Caches。鉴权在同一 SQLite 读事务中核对员工版本、模型状态、显式权限和余额，缓存不能独立授权。缓存更新失败不能导致重复扣款。共享缓存需要另行验证命名空间隔离、失效、撤销及过期策略，不能以员工原始密钥作为缓存键。

## 验证与限制

先构建前端，再按 [README](../README.zh-CN.md#测试) 执行 Rust 和浏览器测试。用临时数据库演练迁移并连续重启两次，核对余额、角色、数据库结构和原有接口。

转发前先登记，失败时停止转发。正常结算在同一事务内写入用量、按结算时价格扣款并删除登记。同一内部请求编号不会重复扣款，新的 HTTP 请求按新调用处理。中断后结果不明的调用须根据上游账单人工核对，网关不会自动重放。

已放行的并发请求可能超额。每个数据库只允许一个实例。本版不提供 MySQL、Redis 和分布式协调。
