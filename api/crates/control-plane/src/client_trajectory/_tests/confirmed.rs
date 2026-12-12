use super::*;

#[derive(Clone, Copy, Debug)]
enum Case {
    Fresh,
    Duplicate,
    WrongRequest,
    WrongFirst,
    LongerArchive,
    UnreadPrefix,
    EmptyPage,
    MissingFrame,
}
struct Writer {
    inner: MemoryWriter,
    case: Case,
    reads: Mutex<Vec<i64>>,
    replayed: Notify,
}
impl Writer {
    fn new(case: Case) -> Arc<Self> {
        Arc::new(Self {
            inner: MemoryWriter::default(),
            case,
            reads: Mutex::default(),
            replayed: Notify::new(),
        })
    }
    fn recorder(self: &Arc<Self>) -> ClientTrajectoryRecorder {
        ClientTrajectoryRecorder::with_writer(self.clone(), ClientTrajectoryTransport::Http)
    }
}
#[async_trait::async_trait]
impl FactWriter for Writer {
    async fn append(&self, input: &AppendClientTrajectoryInput) -> anyhow::Result<()> {
        self.inner.append(input).await
    }
    async fn archive(
        &self,
        input: &AppendClientTrajectoryArchiveInput,
    ) -> anyhow::Result<ClientTrajectoryArchiveReceipt> {
        self.inner.archive(input).await
    }
    async fn archive_confirmed(
        &self,
        input: &AppendClientTrajectoryArchiveInput,
    ) -> anyhow::Result<(ClientTrajectoryArchiveReceipt, Option<i64>)> {
        let mut stored = input.clone();
        let mut first = Some(self.inner.frames.lock().unwrap().len() as i64 + 1);
        match self.case {
            Case::Duplicate => {
                // Same watermark and frame count, but the original part wins.
                stored.frames[0].bytes = br#"{"model":"original"}"#.to_vec();
                first = None;
            }
            Case::WrongFirst => first = Some(2),
            Case::LongerArchive => {
                let mut extra = stored.frames.last().unwrap().clone();
                extra.bytes = b" ".to_vec();
                stored.frames.push(extra);
            }
            Case::UnreadPrefix => {
                let mut prefix = stored.frames[0].clone();
                prefix.bytes = b" ".to_vec();
                stored.frames.insert(0, prefix);
                first = Some(2);
            }
            Case::EmptyPage | Case::MissingFrame => first = None,
            _ => {}
        }
        let mut receipt = self.archive(&stored).await?;
        if matches!(self.case, Case::WrongRequest) {
            receipt.request_id = Uuid::nil();
        }
        Ok((receipt, first))
    }
    async fn discard_unbound(&self, request: Uuid) -> anyhow::Result<()> {
        self.inner.discard_unbound(request).await
    }
    async fn replay(
        &self,
        request: Uuid,
        cursor: i64,
    ) -> anyhow::Result<Vec<ClientTrajectoryArchiveFrame>> {
        self.reads.lock().unwrap().push(cursor);
        let mut page = self.inner.replay(request, cursor).await?;
        if matches!(self.case, Case::MissingFrame) {
            page.remove(0);
        }
        if matches!(self.case, Case::EmptyPage) {
            page.clear();
        }
        self.replayed.notify_one();
        Ok(page)
    }
}
const RESPONSE: &[u8] = br#"{"object":"response","status":"completed","output":[]}"#;

#[tokio::test]
async fn only_exact_fresh_ranges_bypass_durable_replay_at_eof() {
    for case in [
        Case::Fresh,
        Case::Duplicate,
        Case::WrongRequest,
        Case::WrongFirst,
        Case::LongerArchive,
        Case::UnreadPrefix,
        Case::EmptyPage,
        Case::MissingFrame,
    ] {
        let writer = Writer::new(case);
        let recorder = writer.recorder();
        assert!(recorder.bind_run(Uuid::now_v7(), None));
        recorder
            .record(
                ClientTrajectoryFrameKind::Request,
                br#"{"model":"candidate"}"#,
            )
            .await
            .unwrap();
        recorder
            .record(ClientTrajectoryFrameKind::ResponseJson, RESPONSE)
            .await
            .unwrap();
        let result = recorder.complete().await;
        let expected_reads: &[i64] = if matches!(case, Case::Fresh) {
            &[]
        } else {
            &[0]
        };
        assert_eq!(
            writer.reads.lock().unwrap().as_slice(),
            expected_reads,
            "{case:?}"
        );
        if matches!(case, Case::MissingFrame | Case::EmptyPage) {
            assert!(result.is_err());
            continue;
        }
        let receipt = result.unwrap();
        assert_eq!(receipt.request_id, recorder.owner.id);
        assert_eq!(
            receipt.persisted_through,
            if matches!(case, Case::LongerArchive | Case::UnreadPrefix) {
                3
            } else {
                2
            }
        );
        let records = writer.inner.records.lock().unwrap();
        assert!(complete(&records), "{case:?}");
        let models: Vec<_> = records
            .iter()
            .filter_map(|r| match &r.fact {
                ClientTrajectoryFact::Section { section, value, .. } if section == "overview" => {
                    value["model"].as_str()
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            models,
            [if matches!(case, Case::Duplicate) {
                "original"
            } else {
                "candidate"
            }],
            "{case:?}"
        );
    }
}

#[tokio::test]
async fn split_response_keeps_one_decoder_across_late_replay_and_fresh_tail() {
    for late in [false, true] {
        let writer = Writer::new(Case::Fresh);
        let recorder = writer.recorder();
        let flow = Uuid::now_v7();
        if !late {
            assert!(recorder.bind_run(flow, None));
        }
        recorder
            .record(ClientTrajectoryFrameKind::Request, b"{}")
            .await
            .unwrap();
        let mut prefix = vec![b' '; FRAME_BYTES];
        prefix.extend_from_slice(&RESPONSE[..12]);
        recorder
            .record(ClientTrajectoryFrameKind::ResponseJson, &prefix)
            .await
            .unwrap();
        writer.inner.archived.notified().await;
        if late {
            assert!(recorder.bind_run(flow, None));
            tokio::time::timeout(
                std::time::Duration::from_secs(2),
                writer.replayed.notified(),
            )
            .await
            .unwrap();
        }
        recorder
            .record(ClientTrajectoryFrameKind::ResponseJson, &RESPONSE[12..])
            .await
            .unwrap();
        assert_eq!(recorder.complete().await.unwrap().persisted_through, 3);
        assert!(complete(&writer.inner.records.lock().unwrap()));
        let expected: &[i64] = if late { &[0] } else { &[] };
        assert_eq!(writer.reads.lock().unwrap().as_slice(), expected);
    }
}

#[tokio::test]
async fn fresh_interrupted_response_stays_incomplete() {
    let writer = Writer::new(Case::Fresh);
    let recorder = writer.recorder();
    assert!(recorder.bind_run(Uuid::now_v7(), None));
    recorder
        .record(ClientTrajectoryFrameKind::Request, b"{}")
        .await
        .unwrap();
    recorder
        .record(ClientTrajectoryFrameKind::ResponseJson, &RESPONSE[..12])
        .await
        .unwrap();
    assert_eq!(recorder.complete().await.unwrap().persisted_through, 2);
    assert!(writer.reads.lock().unwrap().is_empty());
    assert!(
        matches!(&writer.inner.records.lock().unwrap().last().unwrap().fact,ClientTrajectoryFact::Integrity{status,dropped_count:1,persist_failed_count:0} if status=="incomplete")
    );
}
