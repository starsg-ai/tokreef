# Contributing to TokReef

Use the [private security reporting process](SECURITY.md) for sensitive issues. For regular changes, describe the user impact, keep the scope focused, and include tests and both English and Chinese interface strings when relevant. Do not include real credentials, databases or customer data.

Contributions intentionally submitted for inclusion are licensed under Apache-2.0 in accordance with section 5 of [the license](LICENSE). Keep applicable third-party notices and document new dependencies. Confirm that your employer or client permits the submission where applicable.

Read the [Developer Certificate of Origin 1.1](https://developercertificate.org/). Certify each commit by using `git commit -s` with a name and email that identify you. The sign-off records your right to contribute. It does not assign copyright.

Build the web console before the Rust binary. Run the [test sequence](README.md#tests). Report any missing platform coverage. Write code comments in English. Review the [release checks](docs/release.md) when changing packaging or deployment.

# 贡献指南

敏感问题请走[私下报告流程](SECURITY.zh-CN.md)。普通改动请说明用户影响，控制变更范围，补充测试及必要的中英文界面文案。请勿提交真实凭据、数据库或客户数据。

有意提交给本项目的贡献遵循 [Apache-2.0](LICENSE) 第 5 条。保留第三方声明并说明新增依赖。涉及雇主或客户权利时，请先取得相应授权。

请阅读 [DCO 1.1](https://developercertificate.org/)，使用能够标识贡献者的姓名和邮箱，通过 `git commit -s` 为每次提交签署声明。签署确认贡献权利，不转让版权。

先构建前端，再构建 Rust 程序。按[测试说明](README.zh-CN.md#测试)验证，注明未覆盖平台。代码注释统一使用英文。涉及打包或部署时参照[发布检查](docs/release.zh-CN.md)。
