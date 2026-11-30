use std::{collections::HashMap, fs, io::Write, path::Path, sync::Arc, time::Duration};

use aes::cipher::{KeyIvInit, StreamCipher};
use axum::{Router, routing::get};
use droplet_rs::manifest::{Manifest, ManifestWriterFactory, generate_selected_manifest};
use protobuf::{EnumOrUnknown, Message, MessageField};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, SimplexStream},
    net::{TcpListener, TcpStream},
};
use torrential::{
    downloads::serve::serve_file,
    proto::{
        core::{DropBound, DropBoundType, TorrentialBound, TorrentialBoundType},
        version::{
            VersionQuery, VersionResponse,
            version_response::{
                self,
                manifest::{ChunkData, chunk_data::FileEntry},
            },
        },
    },
    server::accept_drop_server,
    state::AppState,
};

fn version_response(source: &Path, manifest: &Manifest) -> VersionResponse {
    VersionResponse {
        source: MessageField::some(version_response::LibrarySource {
            backend: EnumOrUnknown::new(
                version_response::library_source::LibraryBackend::FLAT_FILESYSTEM,
            ),
            options: serde_json::json!({"baseDir": source, "installerAsset": true}).to_string(),
            ..Default::default()
        }),
        manifest: MessageField::some(version_response::Manifest {
            version: manifest.version.clone(),
            size: manifest.size,
            key: manifest.key.to_vec(),
            chunks: manifest
                .chunks
                .iter()
                .map(|(id, chunk)| {
                    (
                        id.clone(),
                        ChunkData {
                            checksum: chunk.checksum.clone(),
                            iv: chunk.iv.to_vec(),
                            files: chunk
                                .files
                                .iter()
                                .map(|file| FileEntry {
                                    filename: file.filename.clone(),
                                    length: file.length as u64,
                                    start: file.start as u64,
                                    permissions: file.permissions,
                                    ..Default::default()
                                })
                                .collect(),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn library_zip_response(source: &Path, manifest: &Manifest) -> VersionResponse {
    let mut response = version_response(source, manifest);
    response.source.as_mut().unwrap().options =
        serde_json::json!({"baseDir": source.parent().unwrap()}).to_string();
    response.library_path = source.file_name().unwrap().to_str().unwrap().to_owned();
    response
}

async fn index(source: &Path, targets: &[String]) -> Manifest {
    generate_selected_manifest(
        source,
        targets,
        |_| {},
        |_| {},
        None::<&dyn ManifestWriterFactory<Writer = SimplexStream>>,
        None,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn companion_chunks_are_served_over_http_from_the_original_sources() {
    const COUNT: usize = 29_149;
    let sources = tempfile::tempdir().unwrap();
    let root = sources.path();
    let loose = root.join("CUSA03173");
    fs::create_dir_all(loose.join("data")).unwrap();
    let names: Vec<_> = (0..COUNT).map(|i| format!("data/{i:05}.bin")).collect();
    let contents = |i: usize| u32::try_from(i).unwrap().to_le_bytes();
    for (i, name) in names.iter().enumerate() {
        fs::write(loose.join(name), contents(i)).unwrap();
    }

    let wrapped = root.join("Bloodborne.zip");
    let flat = root.join("CUSA03173.zip");
    let mut versions = HashMap::new();
    for (archive, prefix, id) in [(&wrapped, "CUSA03173/", "wrapped"), (&flat, "", "flat")] {
        let mut zip = zip::ZipWriter::new(fs::File::create(archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        let entries: Vec<_> = names.iter().map(|name| format!("{prefix}{name}")).collect();
        for (i, name) in entries.iter().enumerate() {
            let method = if i % 2 == 0 {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            zip.start_file(name, options.compression_method(method))
                .unwrap();
            zip.write_all(&contents(i)).unwrap();
        }
        if !prefix.is_empty() {
            zip.start_file("unrelated.bin", options).unwrap();
            zip.write_all(b"not selected").unwrap();
        }
        zip.finish().unwrap();
        versions.insert(
            id,
            (
                version_response(archive, &index(archive, &entries).await),
                prefix,
            ),
        );
    }
    versions.insert(
        "loose",
        (version_response(&loose, &index(&loose, &names).await), ""),
    );
    versions.insert(
        "full-game-zip",
        (library_zip_response(&flat, &index(&flat, &[]).await), ""),
    );
    versions.insert(
        "file",
        (
            version_response(
                &wrapped,
                &index(&wrapped, &[format!("CUSA03173/{}", names[1])]).await,
            ),
            "CUSA03173/",
        ),
    );
    versions.insert(
        "keep",
        (
            version_response(root, &index(root, &["Bloodborne.zip".into()]).await),
            "",
        ),
    );

    // Respond to the depot's real VERSION_QUERY protocol using fixture manifests.
    let rpc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut peer = TcpStream::connect(rpc.local_addr().unwrap()).await.unwrap();
    let server = accept_drop_server(rpc).await.unwrap();
    let responses = versions.clone();
    let responder = tokio::spawn(async move {
        while let Ok(size) = peer.read_u64_le().await {
            let mut bytes = vec![0; usize::try_from(size).unwrap()];
            peer.read_exact(&mut bytes).await.unwrap();
            let request = DropBound::parse_from_bytes(&bytes).unwrap();
            assert_eq!(request.type_.unwrap(), DropBoundType::VERSION_QUERY);
            let query = VersionQuery::parse_from_bytes(&request.data).unwrap();
            let (version, _) = &responses[query.version_id.as_str()];
            let response = TorrentialBound {
                message_id: request.message_id,
                type_: EnumOrUnknown::new(TorrentialBoundType::VERSION_RESPONSE),
                data: version.write_to_bytes().unwrap(),
                ..Default::default()
            }
            .write_to_bytes()
            .unwrap();
            peer.write_u64_le(response.len() as u64).await.unwrap();
            peer.write_all(&response).await.unwrap();
        }
    });
    let http = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = http.local_addr().unwrap();
    let depot = tokio::spawn(async move {
        let app = Router::new()
            .route(
                "/api/v1/depot/content/{game_id}/{version_id}/{chunk_id}",
                get(serve_file),
            )
            .with_state(Arc::new(AppState {
                server,
                context_cache: Default::default(),
            }));
        axum::serve(http, app).await.unwrap();
    });
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap();
    let expected: HashMap<_, _> = names
        .iter()
        .enumerate()
        .map(|(i, name)| (name.as_str(), contents(i).to_vec()))
        .collect();
    for (id, (version, prefix)) in &versions {
        let mut received = HashMap::<_, Vec<u8>>::new();
        let manifest = version.manifest.as_ref().unwrap();
        assert_eq!(manifest.version, "2");
        for (chunk_id, chunk) in &manifest.chunks {
            let mut bytes = client
                .get(format!(
                    "http://{addr}/api/v1/depot/content/game/{id}/{chunk_id}"
                ))
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap()
                .to_vec();
            ctr::Ctr64LE::<aes::Aes128>::new_from_slices(&manifest.key, &chunk.iv)
                .unwrap()
                .apply_keystream(&mut bytes);
            assert_eq!(format!("{:x}", Sha256::digest(&bytes)), chunk.checksum);
            let mut bytes = bytes.as_slice();
            for entry in &chunk.files {
                let (data, rest) = bytes.split_at(usize::try_from(entry.length).unwrap());
                bytes = rest;
                let name = entry.filename.strip_prefix(prefix).unwrap();
                // The ZIP fixture fits in one range; loose payloads are 4 bytes each.
                assert_eq!(entry.start, 0);
                assert!(received.insert(name, data.to_vec()).is_none());
            }
            assert!(bytes.is_empty());
        }
        match *id {
            "keep" => {
                assert_eq!(received.len(), 1);
                assert_eq!(
                    Sha256::digest(&received["Bloodborne.zip"]),
                    Sha256::digest(fs::read(&wrapped).unwrap())
                );
            }
            "file" => assert_eq!(
                received,
                HashMap::from([(names[1].as_str(), contents(1).to_vec())])
            ),
            _ => assert_eq!(received, expected),
        }
    }
    // The depot did not create any extracted or staged copies of the ZIPs.
    assert_eq!(fs::read_dir(root).unwrap().count(), 3);
    depot.abort();
    responder.abort();
}
