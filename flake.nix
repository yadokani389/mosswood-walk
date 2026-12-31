{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    mosswood-assets.url = "github:yadokani389/mosswood-assets";
    flake-parts.url = "github:hercules-ci/flake-parts";
    treefmt-nix = {
      url = "github:numtide/treefmt-nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    git-hooks = {
      url = "github:cachix/git-hooks.nix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    inputs@{
      nixpkgs,
      flake-parts,
      ...
    }:

    flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];

      imports = with inputs; [
        git-hooks.flakeModule
        treefmt-nix.flakeModule
      ];

      perSystem =
        {
          config,
          pkgs,
          system,
          ...
        }:
        let
          model = inputs.mosswood-assets.packages.${system}.default;
          prepareModel = ''
            mkdir -p assets
            cp ${model}/forest.glb assets/forest.glb
            cp ${model}/sources.json assets/sources.json
          '';
          toolchain = pkgs.rust-bin.stable.latest.default;
          rustPlatform = pkgs.makeRustPlatform {
            cargo = toolchain;
            rustc = toolchain;
          };
          webToolchain = toolchain.override { targets = [ "wasm32-unknown-unknown" ]; };
          webTools = [
            webToolchain
            pkgs.wasm-bindgen-cli
            pkgs.imagemagick
            pkgs.binaryen
            pkgs.python3
          ];
          libraries = with pkgs; [
            wayland
            libxkbcommon
            libX11
            libXcursor
            libXi
            libXrandr
            libxcb
            vulkan-loader
            stdenv.cc.cc.lib
          ];
          libraryPath = pkgs.lib.makeLibraryPath libraries + ":/run/opengl-driver/lib";
        in
        {
          _module.args.pkgs = import nixpkgs {
            inherit system;
            overlays = [ inputs.rust-overlay.overlays.default ];
          };

          packages.model = model;

          packages.default = rustPlatform.buildRustPackage {
            pname = "mosswood-walk";
            version = "0.1.0";
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./src
              ];
            };
            cargoLock.lockFile = ./Cargo.lock;
            postPatch = prepareModel;

            nativeBuildInputs = with pkgs; [
              makeWrapper
              pkg-config
            ];
            buildInputs = libraries;

            postInstall = ''
              mkdir -p "$out/share/mosswood-walk"
              cp -r assets "$out/share/mosswood-walk/"
              wrapProgram "$out/bin/mosswood-walk" \
                --set BEVY_ASSET_ROOT "$out/share/mosswood-walk" \
                --prefix LD_LIBRARY_PATH : "${libraryPath}"
            '';

            meta.mainProgram = "mosswood-walk";
          };

          packages.web = pkgs.stdenv.mkDerivation {
            pname = "mosswood-walk-web";
            version = "0.1.0";
            src = pkgs.lib.fileset.toSource {
              root = ./.;
              fileset = pkgs.lib.fileset.unions [
                ./Cargo.toml
                ./Cargo.lock
                ./src
                ./scripts/web.py
                ./web
              ];
            };
            inherit (config.packages.default) cargoDeps;
            postPatch = prepareModel;
            nativeBuildInputs = webTools ++ [ rustPlatform.cargoSetupHook ];
            buildPhase = ''
              cargo build --offline --locked --profile web --target wasm32-unknown-unknown
            '';
            installPhase = ''
              python3 scripts/web.py target/wasm32-unknown-unknown/web/mosswood-walk.wasm "$out"
            '';
          };

          apps.prepare-assets = {
            type = "app";
            program = pkgs.lib.getExe (
              pkgs.writeShellApplication {
                name = "mosswood-prepare-assets";
                text = ''
                  test -f Cargo.toml
                  mkdir -p assets
                  for name in forest.glb sources.json; do
                    if [ -e "assets/$name" ] && [ ! -L "assets/$name" ]; then
                      echo "Move the existing assets/$name aside before generating it." >&2
                      exit 1
                    fi
                  done
                  nix-store --realise "${model}" --add-root "$PWD/result-model" >/dev/null
                  ln -sfn ../result-model/forest.glb assets/forest.glb
                  ln -sfn ../result-model/sources.json assets/sources.json
                '';
              }
            );
          };

          apps.web = {
            type = "app";
            meta.description = "Serve Mosswood locally on port 18743";
            program = pkgs.lib.getExe (
              pkgs.writeShellApplication {
                name = "mosswood-web";
                text = ''
                  exec ${pkgs.python3}/bin/python3 ${./scripts/web.py} serve ${config.packages.web} "$@"
                '';
              }
            );
          };

          devShells.web = pkgs.mkShell {
            packages = webTools ++ [
              pkgs.nodejs
              pkgs.pnpm
            ];
          };

          apps.default = {
            type = "app";
            meta.description = "Explore the Mosswood forest in first person";
            program = pkgs.lib.getExe config.packages.default;
          };

          devShells.default = pkgs.mkShell {
            inputsFrom = [ config.pre-commit.devShell ];
            inherit (config.packages.default) nativeBuildInputs buildInputs;
            packages = with pkgs; [
              toolchain
              ripgrep
              xorg-server
            ];
            LD_LIBRARY_PATH = libraryPath;
          };

          treefmt = {
            projectRootFile = "flake.nix";
            programs = {
              nixfmt.enable = true;
              rustfmt.enable = true;
              rustfmt.package = toolchain;
              rustfmt.edition = "2024";
              taplo.enable = true;
            };

            settings.formatter = {
              taplo.options = [
                "fmt"
                "-o"
                "reorder_keys=true"
              ];
            };
          };

          pre-commit = {
            check.enable = true;
            settings = {
              settings.rust.check.cargoDeps = config.packages.default.cargoDeps;
              hooks = {
                ripsecrets.enable = true;
                typos = {
                  enable = true;
                  settings.config.default.extend-identifiers.ShadowLodOrigin = "ShadowLodOrigin";
                };
                treefmt.enable = true;
                clippy = {
                  enable = true;
                  packageOverrides.cargo = toolchain;
                  packageOverrides.clippy = toolchain;
                  extraPackages = [
                    pkgs.pkg-config
                    pkgs.wayland
                  ];
                };
              };
            };
          };
        };
    };
}
