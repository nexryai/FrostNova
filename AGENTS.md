# FrostNova

- Run Rust and Node.js builds, formatting, linting, and tests in Docker. Keep development packages and language toolchains off the host.
- Make frequent, focused, signed commits. Check the signature before reporting a commit.
- Ship FrostNova as a single executable with the frontend embedded.
- Deny network access with Landlock before the Tauri window starts, so the restriction covers the WebKitGTK processes. Fail closed when the kernel cannot enforce it. Start external applications through the helper forked before the restriction, and pass it only absolute paths of regular files.
- Let the asset protocol serve only photos the user opens, and allow `file://` URLs only in media elements through the content security policy.
- Build the interface with shadcn/ui components. Do not load user stylesheets. The video player keeps the twilight-cloud interface.
- Keep the default interface usable on Sway, Hyprland, and MangoWM. Expose appearance options, such as window opacity, in the app settings.
