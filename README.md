# Satisfactory load balancer

Pick how many belts go in and how many come out. You get a balancer you can build, shown in 3D, step by step.

![A 4 to 6 balancer](docs/window.png)

- Any number of belts in and out, up to 324, with every output equal
- Nothing blocks: all inputs can run full at once
- Searches for the smallest layout, using all CPU threads
- Uses the game's own models, with items moving on the belts
- Build mode shows each step and the parts it needs
- Move parts by hand and the belts are laid again
- Export a picture, a turning GIF or a design file

## Install

Download from the [latest release](https://github.com/SSnowly/satisfactory-load-balancer/releases/latest):

- **Windows:** run `LoadBalancerApp-win-Setup.exe`. It adds *Load Balancer* to the Start menu and keeps itself up to date: a new version is downloaded in the background and used the next time you start it.
- **Windows, without installing:** `LoadBalancerApp-win-Portable.zip`
- **Command line, Windows or Linux:** the `balancer-cli` archives

## Command line

For servers, or if you'd rather not use a window.

    balancer solve --in 3 --out 4      # make a design and save it
    balancer improve FILE              # keep making a saved design smaller
    balancer info FILE                 # show what is in a design
    balancer bench                     # speed test
    balancer --help                    # all options

Design files (`.balancer`) work in both the app and the command line version.

### In a browser

    balancer --port 8080

This serves the app at `http://localhost:8080`. The program on the PC does the searching, so it carries on when you close the page. The browser needs WebGPU or WebGL2.

Only the same PC can open it unless you add `--host 0.0.0.0`. There is no password, so put a web server that asks for one in front of it before putting it on the internet.

## Build from source

You need [Rust](https://rustup.rs).

    cargo build --release -p load-balancer     # the app
    cargo build --release -p balancer          # command line version
    cargo test -p balancer-core -p balancer -p load-balancer

To include the browser page in the command line version, build it first:

    rustup target add wasm32-unknown-unknown
    cargo run --release -p page
    cargo build --release -p balancer

The Linux command line version also builds from Windows:

    rustup target add x86_64-unknown-linux-musl
    cargo build --release -p balancer --target x86_64-unknown-linux-musl

| Folder | What it holds |
| --- | --- |
| `core/` | solver, layout search, build rules |
| `app/` | window and 3D view |
| `cli/` | command line version and web server |
| `tools/page/` | builds the browser page |
| `tools/extract-models/` | reads the models from an installed game: `dotnet run -c Release -- "<game folder>" ../../assets/models.bin` |

## License

The code is [MIT](LICENSE). The models and textures belong to Coffee Stain Studios, see [CREDITS.md](CREDITS.md). This is a fan-made tool, not made or endorsed by Coffee Stain Studios.
