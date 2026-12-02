# 免费编译额度台账 / Free Build Quota Ledger

实现：`src-tauri/src/build_quota.rs`，数据文件 `build-quota.json`（应用数据目录）。

## 额度池

| 池 | 预算 | 说明 |
|---|---|---|
| github-actions-free | 不设本地上限 | 公开仓库标准 Runner 免费；本地预算仅防失控循环 |
| codemagic-free | 500 macOS 分钟/月 | 免费档，与紫序 LilaShift 共用同一账户，必须区分项目占用 |

## 规则

- 发起构建前调用 `quota_check`：按当月（UTC）台账核算已用分钟（含其他项目占用），预估用量将超预算时阻止并给出原因。
- 构建完成后调用 `quota_record_usage` 回写实际用量（source=dispatched）；其他项目的占用由用户手工登记（source=manual）。
- 台账只记录本机已知用量。GitHub/Codemagic 均无面向免费档的公开实时额度 API，本台账不伪造平台实时数字；平台侧实际用量以各平台账单页为准。
