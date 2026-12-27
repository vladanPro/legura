//! PostgreSQL metadata and grants for the existing private object store.
use crate::{
    media_delete::{DeleteError, DeleteOutcome},
    media_library::MediaLibraryUnavailable,
    media_read::{verify_image, MediaReadError, PrivateMedia},
    media_upload::{MediaUploadError, MediaUploadStorage},
    post_images::{ImageSelection, PostImageError, MAX_ALT_CHARACTERS},
    postgres_local::{active_role, Database},
    published_image::{image_presentation, ImagePresentation, PublishedImage, PublishedImageError},
    storage::{
        LocalStorage, ObjectKey, ObjectRef, ObjectRemoval, StorageError, StoreId, MAX_OBJECT_BYTES,
    },
};
use axonyx_runtime::{
    backend::{AxRuntimeError, AxRuntimeResult},
    server::{AxFileRef, AxFileStorage, AxIncomingFile},
};
use postgres::{GenericClient, IsolationLevel};
use std::path::Path;

pub(crate) struct Media {
    db: Database,
    images: MediaUploadStorage<LocalStorage>,
    store: StoreId,
}

impl Media {
    pub(crate) fn open(
        root: &Path,
        store: StoreId,
        db: Database,
    ) -> Result<Self, MediaLibraryUnavailable> {
        let mut connection = db.connect().map_err(|_| MediaLibraryUnavailable)?;
        if connection.query_one("SELECT EXISTS(SELECT 1 FROM legura_media WHERE store_id <> $1 UNION ALL SELECT 1 FROM legura_media_cleanup WHERE store_id <> $1)", &[&store.as_str()]).map_err(|_| MediaLibraryUnavailable)?.get::<_, bool>(0) {
            return Err(MediaLibraryUnavailable);
        }
        let images = LocalStorage::open(root, store.clone(), MAX_OBJECT_BYTES)
            .map_err(|_| MediaLibraryUnavailable)?;
        Ok(Self {
            db,
            images: MediaUploadStorage::new(images),
            store,
        })
    }

    pub(crate) fn store_id(&self) -> &StoreId {
        &self.store
    }

    fn read_image(
        &self,
        db: &mut impl GenericClient,
        id: &str,
        lock: bool,
    ) -> Result<PrivateMedia, MediaReadError> {
        use MediaReadError::{NotFound, Unavailable};
        let key = ObjectKey::parse(id).map_err(|_| NotFound)?;
        let sql = if lock {
            "SELECT store_id,content_type,byte_size,width,height,sha256 FROM legura_media WHERE id=$1 FOR SHARE"
        } else {
            "SELECT store_id,content_type,byte_size,width,height,sha256 FROM legura_media WHERE id=$1"
        };
        let row = db
            .query_opt(sql, &[&id])
            .map_err(|_| Unavailable)?
            .ok_or(NotFound)?;
        let size = u64::try_from(row.get::<_, i32>(2)).map_err(|_| Unavailable)?;
        let width = u32::try_from(row.get::<_, i32>(3)).map_err(|_| Unavailable)?;
        let height = u32::try_from(row.get::<_, i32>(4)).map_err(|_| Unavailable)?;
        verify_image(
            self.images.store(),
            &self.store,
            key,
            (row.get(0), row.get(1), size, width, height, row.get(5)),
        )
    }

    pub(crate) fn read_for_administrator(
        &self,
        subject: &str,
        id: &str,
    ) -> Result<PrivateMedia, MediaReadError> {
        let mut connection = self.db.connect().map_err(|_| MediaReadError::Unavailable)?;
        let mut tx = connection
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .map_err(|_| MediaReadError::Unavailable)?;
        if active_role(&mut tx, subject, false)
            .map_err(|_| MediaReadError::Unavailable)?
            .as_deref()
            != Some("admin")
        {
            return Err(MediaReadError::Forbidden);
        }
        self.read_image(&mut tx, id, false)
    }

    pub(crate) fn read_site_icon(&self, id: &str) -> Result<PrivateMedia, MediaReadError> {
        let mut connection = self.db.connect().map_err(|_| MediaReadError::Unavailable)?;
        let mut tx = connection
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .map_err(|_| MediaReadError::Unavailable)?;
        if tx.query_opt("SELECT 1 FROM legura_general_settings s JOIN legura_media m ON m.id=s.site_icon_media_id WHERE s.id=1 AND m.id=$1 AND m.store_id=$2", &[&id,&self.store.as_str()]).map_err(|_| MediaReadError::Unavailable)?.is_none() { return Err(MediaReadError::NotFound); }
        self.read_image(&mut tx, id, false)
    }

    pub(crate) fn read_published_post_image(
        &self,
        slug: &str,
        id: &str,
    ) -> Result<PublishedImage, PublishedImageError> {
        use PublishedImageError::{NotFound, Unavailable};
        let mut connection = self.db.connect().map_err(|_| Unavailable)?;
        let mut tx = connection
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
            .map_err(|_| Unavailable)?;
        if tx.query_opt("SELECT 1 FROM legura_posts p JOIN legura_post_images i ON i.post_id=p.id WHERE p.slug=$1 AND p.status='published' AND p.trashed=0 AND i.media_id=$2", &[&slug,&id]).map_err(|_| Unavailable)?.is_none() { return Err(NotFound); }
        let image = self
            .read_image(&mut tx, id, false)
            .map_err(|error| match error {
                MediaReadError::NotFound => NotFound,
                _ => Unavailable,
            })?;
        Ok(PublishedImage { image })
    }

    pub(crate) fn published_post_image_presentation(&self, slug: &str) -> ImagePresentation {
        let Ok(mut connection) = self.db.connect() else {
            return ImagePresentation::default();
        };
        let Ok(mut tx) = connection
            .build_transaction()
            .isolation_level(IsolationLevel::RepeatableRead)
            .read_only(true)
            .start()
        else {
            return ImagePresentation::default();
        };
        let Ok(Some(row)) = tx.query_opt("SELECT i.media_id,i.alt FROM legura_posts p JOIN legura_post_images i ON i.post_id=p.id WHERE p.slug=$1 AND p.status='published' AND p.trashed=0", &[&slug]) else { return ImagePresentation::default(); };
        let id: String = row.get(0);
        image_presentation(
            slug,
            &id,
            row.get(1),
            self.read_image(&mut tx, &id, false).is_ok(),
        )
    }

    pub(crate) fn set_post_image_for_administrator(
        &self,
        subject: &str,
        post_id: &str,
        selection: Option<ImageSelection<'_>>,
    ) -> Result<(), PostImageError> {
        use PostImageError::*;
        let mut connection = self.db.connect().map_err(|_| Unavailable)?;
        let mut tx = connection.transaction().map_err(|_| Unavailable)?;
        if active_role(&mut tx, subject, true)
            .map_err(|_| Unavailable)?
            .as_deref()
            != Some("admin")
        {
            return Err(Forbidden);
        }
        if tx
            .query_opt(
                "SELECT 1 FROM legura_posts WHERE id=$1 AND trashed=0 FOR UPDATE",
                &[&post_id],
            )
            .map_err(|_| Unavailable)?
            .is_none()
        {
            return Err(PostNotFound);
        }
        if let Some(image) = selection {
            if image.alt.chars().count() > MAX_ALT_CHARACTERS || image.alt.contains('\0') {
                return Err(InvalidAlt);
            }
            self.read_image(&mut tx, image.media_id, true)
                .map_err(|error| match error {
                    MediaReadError::NotFound => InvalidImage,
                    _ => Unavailable,
                })?;
            tx.execute("INSERT INTO legura_post_images(post_id,media_id,alt) VALUES ($1,$2,$3) ON CONFLICT(post_id) DO UPDATE SET media_id=excluded.media_id,alt=excluded.alt", &[&post_id,&image.media_id,&image.alt]).map_err(|_| Unavailable)?;
        } else {
            tx.execute(
                "DELETE FROM legura_post_images WHERE post_id=$1",
                &[&post_id],
            )
            .map_err(|_| Unavailable)?;
        }
        tx.commit().map_err(|_| Unavailable)
    }

    pub(crate) fn delete_for_administrator(
        &self,
        subject: &str,
        id: &str,
    ) -> Result<DeleteOutcome, DeleteError> {
        use DeleteError::*;
        ObjectKey::parse(id).map_err(|_| NotFound)?;
        let mut connection = self.db.connect().map_err(|_| Unavailable)?;
        let mut tx = connection.transaction().map_err(|_| Unavailable)?;
        if active_role(&mut tx, subject, true)
            .map_err(|_| Unavailable)?
            .as_deref()
            != Some("admin")
        {
            return Err(Forbidden);
        }
        if tx
            .query_opt(
                "SELECT 1 FROM legura_media WHERE id=$1 AND store_id=$2 FOR UPDATE",
                &[&id, &self.store.as_str()],
            )
            .map_err(|_| Unavailable)?
            .is_none()
        {
            return Err(NotFound);
        }
        if tx
            .query_opt(
                "SELECT 1 FROM legura_post_images WHERE media_id=$1 LIMIT 1",
                &[&id],
            )
            .map_err(|_| Unavailable)?
            .is_some()
        {
            return Err(InUse);
        }
        tx.execute(
            "INSERT INTO legura_media_cleanup(id,store_id) VALUES ($1,$2)",
            &[&id, &self.store.as_str()],
        )
        .map_err(|_| Unavailable)?;
        tx.execute(
            "DELETE FROM legura_media WHERE id=$1 AND store_id=$2",
            &[&id, &self.store.as_str()],
        )
        .map_err(|_| Unavailable)?;
        tx.commit().map_err(|_| Unavailable)?;
        drop(connection);
        self.retry_cleanup_for_administrator(subject, id)
            .or_else(|_| {
                let key = ObjectKey::parse(id).map_err(|_| NotFound)?;
                Ok(DeleteOutcome::CleanupRequired(ObjectRef {
                    store: self.store.clone(),
                    key,
                }))
            })
    }

    pub(crate) fn retry_cleanup_for_administrator(
        &self,
        subject: &str,
        id: &str,
    ) -> Result<DeleteOutcome, DeleteError> {
        use DeleteError::*;
        let key = ObjectKey::parse(id).map_err(|_| NotFound)?;
        let mut connection = self.db.connect().map_err(|_| Unavailable)?;
        let mut tx = connection.transaction().map_err(|_| Unavailable)?;
        if active_role(&mut tx, subject, true)
            .map_err(|_| Unavailable)?
            .as_deref()
            != Some("admin")
        {
            return Err(Forbidden);
        }
        if tx
            .query_opt(
                "SELECT 1 FROM legura_media_cleanup WHERE id=$1 AND store_id=$2 FOR UPDATE",
                &[&id, &self.store.as_str()],
            )
            .map_err(|_| Unavailable)?
            .is_none()
        {
            return Err(NotFound);
        }
        if tx
            .query_opt("SELECT 1 FROM legura_media WHERE id=$1", &[&id])
            .map_err(|_| Unavailable)?
            .is_some()
        {
            return Err(Unavailable);
        }
        let reference = ObjectRef {
            store: self.store.clone(),
            key,
        };
        if matches!(
            self.images.store().remove(&reference),
            Ok(()) | Err(StorageError::NotFound)
        ) && tx
            .execute(
                "DELETE FROM legura_media_cleanup WHERE id=$1 AND store_id=$2",
                &[&id, &self.store.as_str()],
            )
            .is_ok()
            && tx.commit().is_ok()
        {
            Ok(DeleteOutcome::Removed)
        } else {
            Ok(DeleteOutcome::CleanupRequired(reference))
        }
    }
}

impl AxFileStorage for Media {
    fn save_file(&self, capability: &str, file: &AxIncomingFile) -> AxRuntimeResult<AxFileRef> {
        let unavailable = || AxRuntimeError::message("Media metadata could not be saved");
        let mut connection = self.db.connect().map_err(|_| unavailable())?;
        let saved = self
            .images
            .save_image(capability, file)
            .map_err(|error| match error {
                MediaUploadError::UnknownCapability => AxRuntimeError::Forbidden,
                MediaUploadError::InvalidImage(_) => AxRuntimeError::invalid_input("image"),
                MediaUploadError::Busy => {
                    AxRuntimeError::message("Media processing is busy; retry later")
                }
                _ => AxRuntimeError::message("Media storage is unavailable"),
            })?;
        let id = saved.object.reference.key.as_str();
        let store = self.store.as_str();
        let byte_size = i32::try_from(saved.object.byte_size).map_err(|_| unavailable())?;
        if connection.execute("INSERT INTO legura_media(id,store_id,content_type,byte_size,width,height,sha256) VALUES ($1,$2,$3,$4,$5,$6,$7)", &[&id,&store,&saved.content_type,&byte_size,&(saved.width as i32),&(saved.height as i32),&saved.object.sha256]).is_err() {
            if matches!(connection.query_opt("SELECT 1 FROM legura_media WHERE id=$1 UNION ALL SELECT 1 FROM legura_media_cleanup WHERE id=$1 LIMIT 1", &[&id]), Ok(None)) {
                let _ = self.images.store().remove(&saved.object.reference);
            }
            return Err(unavailable());
        }
        Ok(AxFileRef {
            id: id.into(),
            file_name: format!("{id}.{}", saved.extension),
            storage: store.into(),
            content_type: Some(saved.content_type.into()),
            size: saved.object.byte_size,
        })
    }
}
