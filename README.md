# Mosswood Walk

Explore [Mosswood](https://github.com/yadokani389/mosswood-assets) with Bevy.

## Run

```sh
nix run .#
nix run .#web
```

Open http://localhost:18743/ or choose another local port with `nix run .#web -- 18744`.

Restart `nix run .#web` after changes to serve the new build. The local server disables caching, so an ordinary reload picks up updates. A page cached by the old server may need one hard reload (Ctrl+Shift+R).

WASD / mouse: move and look; Space: jump; F4: spectator; B: background; Esc: unlock.

## Build

```sh
nix build
nix build .#web
```

## Development

```sh
nix run .#prepare-assets
nix develop
cargo run --release
```

## License

Code: [MIT](LICENSE). The [Mosswood models](https://github.com/yadokani389/mosswood-assets/blob/main/LICENSE-ASSETS) are CC BY 4.0; third-party Poly Haven assets remain CC0.
