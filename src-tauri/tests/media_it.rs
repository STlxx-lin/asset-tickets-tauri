// 集成测试：素材清单在真实 NAS 上能取到文件（只读）。
//
// 默认跳过；本地用 WMS_DB_IT=1 触发。

#![allow(dead_code)]

#[path = "../src/paths.rs"]
mod paths;

use std::path::Path;

// files.rs 依赖 paths，单独把 list_media 的等价逻辑跑一遍也行；
// 这里直接引用项目模块，保证测的是同一份实现。
#[path = "../src/files.rs"]
mod files;

#[test]
fn lists_media_from_a_real_order_folder() {
    if std::env::var("WMS_DB_IT").as_deref() != Ok("1") {
        eprintln!("skipped: set WMS_DB_IT=1 to scan the real share");
        return;
    }

    let root = paths::volumes().join("02图像部").join("02视频部");
    if !root.is_dir() {
        eprintln!("skipped: {} unreachable", root.display());
        return;
    }

    // 找一个含「源文件」的工单目录
    let mut target = None;
    for dept in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if !dept.path().is_dir() {
            continue;
        }
        for order in std::fs::read_dir(dept.path()).into_iter().flatten().flatten() {
            let src = order.path().join("源文件");
            if src.is_dir() {
                target = Some(src);
                break;
            }
            // 可能隔一层状态目录
            for sub in std::fs::read_dir(order.path()).into_iter().flatten().flatten() {
                let inner = sub.path().join("源文件");
                if inner.is_dir() {
                    target = Some(inner);
                    break;
                }
            }
            if target.is_some() {
                break;
            }
        }
        if target.is_some() {
            break;
        }
    }

    let Some(dir) = target else {
        println!("share reachable but no 源文件 folder found");
        return;
    };
    println!("scanning {}", dir.display());

    let media = files::list_media(&dir, 500);
    println!("files = {}", media.len());
    for file in media.iter().take(5) {
        println!("  [{}] {} ({} B)", file.kind, file.rel_path, file.size);
    }
    assert!(!media.is_empty(), "源文件目录里应能列出文件");
    assert!(
        media.iter().all(|f| !f.full_path.is_empty()),
        "每个文件都要有绝对路径"
    );
    assert!(
        media.iter().any(|f| f.kind == "video" || f.kind == "image"),
        "应有视频或图片文件"
    );
}

#[test]
fn missing_directory_yields_empty_list() {
    let media = files::list_media(Path::new(r"\\nonexistent-host\nowhere"), 10);
    assert!(media.is_empty(), "不存在的目录应返回空，而不是报错");
}
