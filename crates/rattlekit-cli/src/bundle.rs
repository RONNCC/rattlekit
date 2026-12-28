//! `rattlekit bundle`: a release build, packaged as a Debian `.deb`.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use rattlekit_config::Config;

use crate::dev::{exit_like, Error};
use crate::info::require_tool;

/// What the webview needs at run time. Ubuntu 24.04's `libgtk-3-0t64` provides
/// `libgtk-3-0`.
const DEPENDS: &str = "libwebkit2gtk-4.1-0, libgtk-3-0";

/// Build the app and write `target/bundle/<name>_<version>_<arch>.deb`.
pub fn run() -> Result<(), Error> {
    if !cfg!(target_os = "linux") {
        return Err(Error::from(
            "`rattlekit bundle` makes Linux packages; there is no macOS or Windows installer yet"
                .to_string(),
        ));
    }
    require_tool(
        "dpkg-deb",
        "dpkg-deb",
        "to write the .deb package",
        "install your distribution's `dpkg` package",
    )?;
    let built = crate::build::release()?;
    let [binary] = built.binaries.as_slice() else {
        return Err(Error::from(format!(
            "a package needs exactly one executable, and the build produced {}",
            built.binaries.len()
        )));
    };
    let project = built.config_path.parent().unwrap_or(Path::new("."));
    let package = Package::new(&built.config)?;
    let out = project.join("target/bundle");
    let root = out.join(&package.name);
    let fail = |what: &Path| {
        let what = what.display().to_string();
        move |e: std::io::Error| Error::from(format!("could not write `{what}`: {e}"))
    };
    if root.exists() {
        std::fs::remove_dir_all(&root).map_err(fail(&root))?;
    }
    package.lay_out(&root, binary, &icons(project, &built.config.bundle.icon)?)?;

    let deb = out.join(package.file_name());
    let status = Process::new("dpkg-deb")
        .args(["--root-owner-group", "--build"])
        .arg(&root)
        .arg(&deb)
        .status()
        .map_err(|e| format!("could not run dpkg-deb: {e}"))?;
    exit_like(status, "dpkg-deb")?;
    std::fs::remove_dir_all(&root).map_err(fail(&root))?;
    println!("bundled {}", deb.display());
    Ok(())
}

/// One icon from `bundle.icon`, with the size the icon theme files it under.
struct Icon {
    path: PathBuf,
    size: u32,
}

/// The square PNGs among `bundle.icon`; other formats are for other systems.
fn icons(project: &Path, listed: &[String]) -> Result<Vec<Icon>, Error> {
    let mut icons = Vec::new();
    for name in listed {
        if !name.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        let path = project.join(name);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("bundle.icon: cannot read `{}`: {e}", path.display()))?;
        match png_size(&bytes) {
            Some((width, height)) if width == height => icons.push(Icon { path, size: width }),
            _ => {
                return Err(Error::from(format!(
                    "bundle.icon: `{name}` is not a square PNG"
                )))
            }
        }
    }
    Ok(icons)
}

/// Width and height from a PNG's header chunk.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.get(..24)?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([0, 1, 2, 3].map(|i| header[at + i]));
    Some((number(16), number(20)))
}

/// The names a package goes by.
struct Package {
    /// Debian package name, also the command and icon name.
    name: String,
    title: String,
    version: String,
    arch: &'static str,
}

impl Package {
    fn new(config: &Config) -> Result<Self, Error> {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "amd64",
            "aarch64" => "arm64",
            other => return Err(Error::from(format!("no Debian architecture for {other}"))),
        };
        Ok(Self {
            name: package_name(&config.product_name)?,
            title: config
                .product_name
                .chars()
                .filter(|c| !c.is_control())
                .collect(),
            version: package_version(&config.version)?,
            arch,
        })
    }

    fn file_name(&self) -> String {
        format!("{}_{}_{}.deb", self.name, self.version, self.arch)
    }

    fn control(&self) -> String {
        format!(
            "Package: {}\nVersion: {}\nArchitecture: {}\nMaintainer: Unknown <unknown@localhost>\n\
             Depends: {DEPENDS}\nSection: utils\nPriority: optional\nDescription: {}\n",
            self.name, self.version, self.arch, self.title
        )
    }

    fn desktop_entry(&self, has_icon: bool) -> String {
        let icon = if has_icon {
            format!("Icon={}\n", self.name)
        } else {
            String::new()
        };
        format!(
            "[Desktop Entry]\nType=Application\nName={}\nExec={}\n{icon}Terminal=false\nCategories=Utility;\n",
            self.title, self.name
        )
    }

    /// Writes the tree `dpkg-deb` packs.
    fn lay_out(&self, root: &Path, binary: &Path, icons: &[Icon]) -> Result<(), Error> {
        let write = |relative: String, contents: &[u8], mode: u32| -> Result<(), Error> {
            let path = root.join(relative);
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, contents))
                .and_then(|()| set_mode(&path, mode));
            written.map_err(|e| Error::from(format!("could not write `{}`: {e}", path.display())))
        };
        let read = |path: &Path| {
            std::fs::read(path)
                .map_err(|e| Error::from(format!("could not read `{}`: {e}", path.display())))
        };
        write("DEBIAN/control".into(), self.control().as_bytes(), 0o644)?;
        write(format!("usr/bin/{}", self.name), &read(binary)?, 0o755)?;
        write(
            format!("usr/share/applications/{}.desktop", self.name),
            self.desktop_entry(!icons.is_empty()).as_bytes(),
            0o644,
        )?;
        for icon in icons {
            let size = icon.size;
            write(
                format!(
                    "usr/share/icons/hicolor/{size}x{size}/apps/{}.png",
                    self.name
                ),
                &read(&icon.path)?,
                0o644,
            )?;
        }
        // dpkg-deb refuses a control folder a strict umask left unreadable.
        set_mode(&root.join("DEBIAN"), 0o755)
            .map_err(|e| Error::from(format!("could not prepare the package: {e}")))
    }
}

fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// A Debian package name: lowercase letters, digits, `+`, `-` and `.`, at
/// least two of them, starting with a letter or digit.
fn package_name(product: &str) -> Result<String, Error> {
    let mapped: String = product
        .chars()
        .map(|c| match c.to_ascii_lowercase() {
            c @ ('a'..='z' | '0'..='9' | '+' | '.') => c,
            _ => '-',
        })
        .collect();
    let name = mapped
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let name = name.trim_start_matches(['+', '.', '-']);
    if name.len() < 2 {
        return Err(Error::from(format!(
            "productName `{product}` gives no package name: it needs two letters or digits"
        )));
    }
    Ok(name.to_string())
}

/// A Debian version. A `-` there starts the packaging revision, so a
/// pre-release is written with `~`, which also sorts it before the release.
fn package_version(version: &str) -> Result<String, Error> {
    let version = version.replace('-', "~");
    let valid = version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '~'));
    if valid {
        Ok(version)
    } else {
        Err(Error::from(format!(
            "version `{version}` is not one a .deb can carry: start with a digit, as in 1.2.0"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_versions_fit_debian() {
        assert_eq!(package_name("My App!").unwrap(), "my-app");
        assert_eq!(package_name("rattle-todo").unwrap(), "rattle-todo");
        assert_eq!(package_name("../.x y").unwrap(), "x-y");
        assert!(package_name("é").is_err());
        assert_eq!(package_version("1.2.0").unwrap(), "1.2.0");
        assert_eq!(package_version("1.0.0-beta.1").unwrap(), "1.0.0~beta.1");
        assert!(package_version("v1").is_err());
        assert!(package_version("1\nDepends: x").is_err());
    }

    #[test]
    fn reads_a_png_header() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend(128u32.to_be_bytes());
        png.extend(64u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((128, 64)));
        assert_eq!(png_size(b"not a png, but long enough to read"), None);
        assert_eq!(png_size(b"short"), None);
    }

    #[test]
    fn lays_out_the_package() {
        let root = std::env::temp_dir().join(format!("rattlekit-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let binary = root.join("built");
        std::fs::write(&binary, "#!/bin/sh\n").unwrap();
        let icon = root.join("icon.png");
        std::fs::write(&icon, "png").unwrap();
        let package = Package {
            name: "demo".into(),
            title: "Demo".into(),
            version: "0.1.0".into(),
            arch: "amd64",
        };
        let tree = root.join("tree");
        let icons = [Icon {
            path: icon,
            size: 32,
        }];
        assert!(package.lay_out(&tree, &binary, &icons).is_ok());
        assert_eq!(package.file_name(), "demo_0.1.0_amd64.deb");
        let read = |path: &str| std::fs::read_to_string(tree.join(path)).unwrap();
        assert!(read("DEBIAN/control").contains("Package: demo\n"));
        assert!(read("usr/share/applications/demo.desktop").contains("Exec=demo\nIcon=demo\n"));
        assert_eq!(read("usr/bin/demo"), "#!/bin/sh\n");
        assert_eq!(read("usr/share/icons/hicolor/32x32/apps/demo.png"), "png");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
