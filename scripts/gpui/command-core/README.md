# 命令方块的离线光照

启动器直接使用已审核的资源。只有重制美术才需要这里的工具。场景在 [bake.py](bake.py) 里从几何体、程序材质和光源构造，没有输入贴图。灯片、同色锥形光和近处散射光同属一个光组，环境照明单独成组。两侧各七灯，顶部五灯。

## 生成

在仓库根目录使用独立的 Python 3.13 环境（本次 `bpy 5.3.1`，OptiX）、Rust 1.100 和可解析 `sharp 0.35.5` 的 Node 环境。显卡压力和磁盘开销较大，以下步骤只在制作用机上手动运行。每次选新的输出目录。运行时无需上述环境。

```powershell
$ErrorActionPreference = "Stop"
$root = (New-Item -ItemType Directory -Path ./local-light-study).FullName
$tool = "scripts/gpui/command-core"
$captures = @()
foreach ($pitch in 21,27,33) {
    foreach ($yaw in 23,35,47) {
        $dest = Join-Path $root "y${yaw}p${pitch}"
        $samples = if ($yaw -eq 35 -and $pitch -eq 27) { 1792 } else { 1344 }
        python "$tool/bake.py" $dest --studio --basis --passes --raw --glow 0 --size 1728 --samples $samples --yaw $yaw --pitch $pitch
        if (!$?) { throw "Cycles failed at $dest" }
        $captures += $dest
    }
}
cargo run --manifest-path "$tool/transport/Cargo.toml" --locked --release -- "$root/linear" @captures
if (!$?) { throw "EXR processing failed" }
node "$tool/compile.mjs" "$root/linear" "$root/maps" lighting
```

可选参考成片用 `python scripts/gpui/command-core/bake.py <新目录> --studio --rig --size 2304 --samples 1792 --blend --raw --yaw 35 --pitch 27`。成片包含调色和镜头扩散，用来核对整体观感。九组输入另存线性多层 EXR、相机参数和灯片位置。

## 编译和验证

[光照转换工具](transport/src/main.rs)核对相机和每个光组，先在原始线性空间检验逐灯求和。按逐通道贡献分配去噪结果，将各灯的 RGB 投影到它的发光色上，以对数编码保留高光。三档环境图共用视角。灯光通道含玻璃透射、反射、间接照明和体积，额外保留近景灯片小图。PNG 的第四通道和前三个一样存光照能量，不能按透明度处理。

检查新目录里的三张 WebP、两张 PNG，确认来源后将同名贴图放入 `desktop-gpui/assets`。Windows 上用产品着色器出静帧和分辨率对照。指定**尚不存在**的绝对路径，测试会写出未压缩的动画帧和时间戳数据。

```powershell
$env:YLMCL_CORE_PROOF = Join-Path $root "proof"
cargo test --release --locked --manifest-path desktop-gpui/Cargo.toml --features ui-replay --bin ylmcl-gpui measure_command_block -- --ignored --test-threads=1
if (!$?) { throw "D3D11 render failed" }
node "$tool/compile.mjs" $env:YLMCL_CORE_PROOF "$root/posters" stills
```

核对静帧、逐灯和视差，更新两个同名静帧及[媒体审核记录](../../public-assets/reviewed-media.json)。制作目录、混合工程、原始 EXR 和录制帧均留在本地。运行时在有限机位间重投影，低分辨率响应图会丢失一部分色偏、细微遮挡和焦散。机位、灯色或几何变化需要重新评估光照数据。结果及测量口径见[阶段记录](../../../docs/research/STAGE6.md)。
