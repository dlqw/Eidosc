# Eidos 1.4.0 之后尚未发布的变更

自举编译器已经支持了[创建应用程序和库](../docs/projects.md#如何创建项目)的命令。开发者可以用 `eidosc new PATH` 创建应用程序，也可以用 `eidosc new PATH --lib` 创建库。因为两个模板都会生成清单和空的锁文件，所以开发者可以立即使用 `--locked` 离线检查项目。

至于已有目录，开发者可以运行 [`eidosc init`](../docs/projects.md#如何初始化已有目录) 来初始化项目。编译器会自动查找入口文件，开发者也可以用 `--entry hello.eidos` 指定已有文件。两个命令都会接受 `--name` 指定的包名，并且会拒绝覆盖已有项目。
