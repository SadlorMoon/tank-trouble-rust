# Linux x86-64 便携 Go SDK

解压后在本目录执行以下命令，无需系统安装 Go、GCC 或 Python。

~~~sh
./build.sh free
cd free
./bin/tank_arena --bot cmd:./my_go_bot --bot laika --seed 4399 --rounds 1 --json
~~~

省钱档将两处 free 换成 saver，正式训练前按该档说明执行 ./bin/tank_arena budget 开表。
编译不会启动竞技场。自定义代码在各档 templates/go 内。冻结提交时带上 my_go_bot、bot.json 和 sdk/libtank_sim.so，不要提交工具链。Python 训练脚本另需 Python 3。
可在自己的 Go 模块内使用本目录的 go.sh build，默认离线。首次编译会用到用户缓存，建议预留 2 GB 可写空间。解压目录和临时目录须允许执行程序。

内含 Go 1.27.5 与 Zig 0.14.1，保留工具链原始许可证。两个档位中各自的 SHA256SUMS 校验原始 SDK 文件。
