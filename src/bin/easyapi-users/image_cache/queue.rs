use super::*;
use redis::streams::{StreamInfoGroupsReply, StreamRangeReply};

const STREAM: &str = "image_tasks:queue";
const GROUP: &str = "easysub2api-workers";

async fn entries(cache: &mut Cache, start: &str, end: &str) -> Result<StreamRangeReply> {
    redis::cmd("XRANGE")
        .arg(STREAM)
        .arg(start)
        .arg(end)
        .arg("COUNT")
        .arg(256)
        .query_async(&mut cache.0)
        .await
        .ok()
        .context("cannot read image stream")
}

impl Stage {
    fn queue_entry(&mut self, entry: redis::streams::StreamId, audit: &mut Audit) -> Result<()> {
        let id: String = entry
            .get("task_id")
            .context("invalid image queue message")?;
        ensure!(valid_id(&id), "invalid image queue identity");
        self.write_frame(&format!("image-message:{}", audit.messages), id.as_bytes())?;
        audit.messages += 1;
        Ok(())
    }

    pub(super) async fn collect_image_queue(
        &mut self,
        cache: &mut Cache,
        audit: &mut Audit,
    ) -> Result<()> {
        let exists: bool = redis::cmd("EXISTS")
            .arg(STREAM)
            .query_async(&mut cache.0)
            .await
            .ok()
            .context("cannot inspect image stream")?;
        if !exists {
            return Ok(());
        }
        let groups: StreamInfoGroupsReply = redis::cmd("XINFO")
            .arg("GROUPS")
            .arg(STREAM)
            .query_async(&mut cache.0)
            .await
            .ok()
            .context("cannot inspect image consumer groups")?;
        let group = groups.groups.into_iter().find(|g| g.name == GROUP);
        let mut start = group
            .as_ref()
            .map_or_else(|| "-".into(), |g| format!("({}", g.last_delivered_id));
        loop {
            let page = entries(cache, &start, "+").await?;
            let Some(last) = page.ids.last() else { break };
            start = format!("({}", last.id);
            for entry in page.ids {
                self.queue_entry(entry, audit)?;
            }
        }
        if group.is_none() {
            return Ok(());
        }
        start = "-".into();
        loop {
            let page: Vec<(String, String, i64, i64)> = redis::cmd("XPENDING")
                .arg(STREAM)
                .arg(GROUP)
                .arg(&start)
                .arg("+")
                .arg(256)
                .query_async(&mut cache.0)
                .await
                .ok()
                .context("cannot inspect pending image messages")?;
            let Some(last) = page.last() else { break };
            start = format!("({}", last.0);
            for (id, _, _, _) in page {
                if let Some(entry) = entries(cache, &id, &id).await?.ids.into_iter().next() {
                    self.queue_entry(entry, audit)?;
                } else {
                    audit.trimmed_pending += 1;
                }
            }
        }
        Ok(())
    }
}
