# 用紫序测试跨项目协作

[DualAgent 文档](README.md) · [紫序测试分支](https://github.com/fafa888uk/LilaShift-3.0/tree/dualagent/lilashift-acceptance) · [基线提交](https://github.com/fafa888uk/LilaShift-3.0/commit/860fc6ae693e7db0d36fa1ac3d4cf92379bef63f)

## 已完成：基线测试

从紫序的 `main` 提交 `860fc6a` 创建了 `dualagent/lilashift-acceptance`，独立检出后手动运行 `python3 tests/LocalizationTests.py`，6 项通过。这一步没有修改紫序的源码，只用于确认联调前的测试状态。

## 待验证：分别开发、交叉评审

计划在两个独立的 Git Worktree 中分开处理本地化测试和壁纸预览的辅助功能，分别使用 Muse Code 与 Codex。每个工作树从测试分支派生，互相检查提交或差异，记录测试命令、结果、待修复项和评审结论。

记录截止时，两项服务的账号授权、两边的源码提交、交叉评审、修复和目标平台构建结果仍不完整。上面的 6 项基线测试不代表联调已通过。该测试分支不用于正式发布。
