# FrostNova

- Run Rust and Node.js builds, formatting, linting, and tests in Docker. Keep development packages and language toolchains off the host.
- Make frequent, focused, signed commits. Check the signature before reporting a commit.
- Keep the Tauri process and its webview out of image and media decoding. Send the webview only decoded pixels and samples, and keep images and media elements blocked by the content security policy. Pass read-only file descriptors to child processes and apply Landlock before reading untrusted content. Fail closed when the required restrictions cannot be enforced.
- Build the interface with shadcn/ui components. Do not load user stylesheets. The video player keeps the twilight-cloud interface.
- Keep the default interface usable on Sway, Hyprland, and MangoWM. Expose appearance options, such as window opacity, in the app settings.
