# M5-2A与下载中心导航组合验收

日期：2026-11-06；leader。裁定：接收2A契约及导航首切片作为后续开发候选，关闭[第一批审查](M5-FIRST-REVIEW.md)中的两处代码阻塞；未认定统一下载中心已完成真实获取或一次安装。现行分工只看[ROADMAP §9](ROADMAP.md#9-当前调度与交付接点)。

## 输入与组合

- 共同输入4a44d9f；后端54b383e及修补25181aca2c8ffba3c4790fa1c0844a697e0c659f；前端968acac及修补a4dd345648bfffa0963da8cd8cf1987929a11af6。
- 独立树workspaces/ylmcl-m5-2a-accept / codex/leader-m5-2a-accept；组合提交485c5c0af6318e874b1540f051a9af21d32db4ac。后续仅报告/协调提交不改变本次产品指纹。来源未提交LOG/NOTES/CURRENT保持原状，不代提交；已提交前端W138保留来源，其他历史重号按来源SHA定位。
- 组合main资料与W6、后端明确产品提交、前端明确提交；未修改生产逻辑。W6真实窗口/公网未验不因本轮自动关闭，产品尚未合入main。

## 两处阻塞的复核

- 前端：下载中心native游戏分类恢复NativeCreateDialog过渡入口，沿nativeInstanceStore.create/select回到真实实例页，再调用原start_instance_install。空实例用户已有功能恢复可达；没有新安装状态机，未用替身充当native运行实现。
- 后端：Ready+未解决conflicts被validate拒绝且is_submittable为false；无冲突Ready、NeedsChoice、Stale和空files有相应回归。纯函数不承担真实目标/fingerprint/依赖提交复核，2B仍须实现。
- 冻结fixture的preview保留原Ready+conflicts矛盾输入，目前是**负例**，消费方必须拒绝提交；正常正例在测试中显式解除冲突。不得直接把整份样本当“成功响应”，也不为通过消费测试削弱断言。该解释不改变原wire或fixture。

## 主控本轮验证

以下均在组合工作树运行，绑定485c5c0的产品代码；不是沿用实施者统计：

- root：cargo fmt --all -- --check；cargo test --workspace --offline --locked -- --test-threads=1：**589 passed / 0 failed / 1 ignored**，35组统计，exit0。
- frontend：pnpm install --offline --frozen-lockfile、pnpm test（**97/0**）、pnpm build、串行pnpm build:native均exit0；不并发写同一dist。
- 独立Tauri：cargo test --manifest-path frontend/src-tauri/Cargo.toml --offline --locked：**9/0**（lib5、main2、account2），exit0。
- IPC替身浏览器回归：native模式Vite + headless Edge，运行原native-create.browser.mjs，空实例→中心→创建→既有安装命令PASS；是自动化UI/命令接线证据，**不是真实Tauri、真实创建/下载或进入世界**。自建测试服务已停止。
- repository统一入口：Node **22/0**、Windows暂存 **3/0**；导航/档案和协调检查通过。测试过程仅当前进程设置TMP/TEMP、debug=0及系统PowerShell模块路径，复用编译缓存；无全局环境修改，无实例/世界复制。
- 原owner的fmt/clippy记录作为补充来源，本轮未另跑Clippy。未构建或验收新的发行制品，未推送/创建Release。

## 架构接点与下一步边界

- contract保持v2加法；组件ID开放，状态区分，preview/native分离；app辅助函数没有新任务或状态所有者。
- 前端的shader/resourcepack/datapack是路由/展示ID，wire为shader_pack/resource_pack/data_pack；消费时使用单一显式映射和fixture守卫，不强行令路由等于wire。
- 本批只有类型/样本与导航。不存在真实新catalog命令、社区检索服务或一次创建安装用例。下轮先交可调用的目录接点，不能仅根据类型存在就invoke猜测的命令。
- 下一后端包限2B-1：既有游戏目录+精确游戏版本下的真实组件目录能力、最小请求与app服务签名、CLI调用和来源/错误样本；先给小SHA，不顺带完成所有安装/资源/去重服务。
- 下一前端包限2A消费及2B-1目录页：Rust形状镜像/fixture校验、分类映射、可用性与冲突/负例展示、选择失效处理；后端签名冻结前用测试/显式preview驱动，native保持真实过渡入口。后端2B-1小SHA到位后再接Tauri薄适配与原生目录请求。
- 一次确认创建并安装及幂等/继续记录属于随后2B-2，必须app持有真实持久行为；不能把dedupe_key/resume_of字符串或前端按钮当实现。初始模组与其他类型按后续包接入。
