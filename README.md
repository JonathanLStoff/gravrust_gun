# GravRust Gun

Pick up blocks and entities, carry them in front of you and launch them.

## Screenshots

![01_texture_showcase](screenshots/01_texture_showcase.png)

## Installing

Install `gravrust_gun` from the **Horizon Launcher** Mods browser or download the latest `.hmod` release from [Releases](https://github.com/JonathanLStoff/gravrust_gun/releases/latest) and place it in `horizon-native-mods/`.

## Building from Source

This repository is mounted as a submodule at `mods/gravrust_gun` inside [`JonathanLStoff/rekkit`](https://github.com/JonathanLStoff/rekkit) (which provides the shared `rekkit_core`, `rekkit_hooks`, and `horizon` workspace crates):

```bash
git clone --recurse-submodules https://github.com/JonathanLStoff/rekkit.git
cd rekkit
make hooks-cargo MOD=gravrust_gun ARGS="test"
python scripts/package_hooks.py gravrust_gun
```

## Contributors

- **Taylor Gratzer** ([@Nickardson](https://github.com/Nickardson))
- **Jonathan Stoff** ([@JonathanLStoff](https://github.com/JonathanLStoff))

Built as part of [`JonathanLStoff/rekkit`](https://github.com/JonathanLStoff/rekkit). See [CONTRIBUTORS.md](CONTRIBUTORS.md) for full credits.

## License

Distributed under `MIT`. See [LICENSE](LICENSE).
