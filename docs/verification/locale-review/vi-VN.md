# Vietnamese (`vi-VN`) review sheet

**Status: not reviewed.** The strings below are engineering placeholders. No native reader has reviewed them and they are not approved for clinical use.

Read [the instructions](README.md) first. Fill in only the eight review fields at the end of each entry.

## Reviewer record

- Name:
- Qualification (native reader of the language, clinical or technical background):
- Screenshots used (commit):

## On-screen strings

### `STR-HELLO-NOTICE`

- en-US source: Demonstration software only. Not for clinical use or patient monitoring.
- Current: Chỉ là phần mềm trình diễn. Không dùng cho mục đích lâm sàng hoặc theo dõi bệnh nhân.
- Line breaking: wrapped at 320 px
- On screen: hello_world `notice` (Label), box 752x64 px, current text 319 px on 2 line(s)
- Layout id: 6d42524f
- Context: Notice under the hello_world viewport. At most 3 lines of 320 px each fit the 64 px box.
- Safety relevance: High: the statement that the software must not be used clinically or for patient monitoring.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-HELLO-WORLD`

- en-US source: Hello World!
- Current: Xin chào thế giới!
- Line breaking: single line
- On screen: endoscope_monitor `emergency-halt` (CriticalButton), box 160x72 px, current text 122 px on 1 line(s)
- On screen: hello_world `hello-world-label` (CriticalButton), box 752x48 px, current text 122 px on 1 line(s)
- Layout id: e6b08552
- Context: Greeting used as a button label. In endoscope_monitor it stands in for the label of the emergency-halt button (a substitution recorded in docs/parity/evidence-comparison.md); do not judge it as halt wording.
- Safety relevance: The button carries a safety-critical annotation; the wording itself is demonstration filler.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-ACK`

- en-US source: ACKNOWLEDGE
- Current: XÁC NHẬN
- Line breaking: single line
- On screen: class_c_monitor `ack-button` (Button), box 240x64 px, current text 77 px on 1 line(s)
- On screen: endoscope_monitor `freeze` (Button), box 120x72 px, current text 77 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 77 px on 1 line(s)
- Layout id: 241b5ff4
- Context: Button that acknowledges the latched status. On NeuroSense 500 it sits directly under the patient identifier field. In endoscope_monitor it also stands in for the freeze button label and a fourth classifier state.
- Safety relevance: High: operator action on an alert (REQ-NS-004).
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-ALERT`

- en-US source: ALERT
- Current: CẢNH BÁO
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 77 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 77 px on 1 line(s)
- Layout id: c1d33711
- Context: Status indicator, state 1: shown live, without latching, while the patient is read as awake under anaesthesia monitoring. No scripted scenario reaches this state, so no screenshot shows it; judge it in the position of the two other states.
- Safety relevance: High: monitor status (REQ-NS-003).
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-EEG-TRACE-CAPTION`

- en-US source: RAW EEG
- Current: EEG THÔ
- Line breaking: single line
- On screen: class_c_monitor `eeg-trace-caption` (Label), box 300x20 px, current text 65 px on 1 line(s)
- Layout id: 5b8eb10e
- Context: Caption above the unprocessed EEG waveform.
- Safety relevance: Medium: tells the operator which signal the trace shows.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-FAULT`

- en-US source: FAULT
- Current: SỰ CỐ
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 45 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 45 px on 1 line(s)
- Layout id: 246edac1
- Context: Status indicator, state 2 (red). In the demonstration it is latched when burst suppression (a finding about the patient signal, not a device breakdown) is detected, until acknowledged.
- Safety relevance: High: the most severe monitor status (REQ-NS-003).
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-NOMINAL`

- en-US source: NOMINAL
- Current: BÌNH THƯỜNG
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 105 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 105 px on 1 line(s)
- Layout id: 0619feed
- Context: Status indicator, state 0 (green): shown when the patient is not read as awake and no burst-suppression status is latched.
- Safety relevance: High: monitor status (REQ-NS-003). Must be unmistakably different from the two other states.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-PATIENT-ID`

- en-US source: PATIENT ID
- Current: MÃ BỆNH NHÂN
- Line breaking: single line
- On screen: class_c_monitor `patient-id-caption` (Label), box 200x24 px, current text 116 px on 1 line(s)
- On screen: endoscope_monitor `screen-title` (Label), box 338x72 px, current text 116 px on 1 line(s)
- Layout id: 115988c3
- Context: Caption above the patient identifier input field. In endoscope_monitor it stands in for the screen title.
- Safety relevance: High: patient identification (REQ-NS-005); the caption carries a safety-critical annotation.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `STR-NS-TITLE`

- en-US source: NeuroSense 500 - Depth of Anesthesia
- Current: NeuroSense 500 - Độ sâu gây mê
- Line breaking: single line
- On screen: class_c_monitor `device-title` (Label), box 340x48 px, current text 233 px on 1 line(s)
- Layout id: 10368daa
- Context: Top bar title of NeuroSense 500. The product name stays as it is.
- Safety relevance: Identifies the device and what it measures.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

## User manual prose

Host documentation, never drawn by the device: [the generated manual](../../../generated/manual/class_c_monitor/vi-VN/manual.md) shows it with its pictures. There is no length budget.

### `manual:title`

- en-US source: NeuroSense 500 — User manual (demonstration)
- Current: NeuroSense 500 — Hướng dẫn sử dụng (trình diễn)
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:intro`

- en-US source: This manual illustrates the NeuroSense 500 demonstration application. It is generated from the application's own rendering. NeuroSense 500 is a demonstration with simulated signals: it is not a medical device and must not be used on patients.
- Current: BẢN DỊCH TẠM, CHƯA ĐƯỢC NGƯỜI BẢN NGỮ RÀ SOÁT, không dùng cho mục đích lâm sàng (unreviewed engineering placeholder, not approved for clinical use). Hướng dẫn này minh họa ứng dụng trình diễn NeuroSense 500 và được tạo từ chính hình ảnh do ứng dụng kết xuất. NeuroSense 500 là bản trình diễn với tín hiệu mô phỏng: đây không phải thiết bị y tế và không được dùng cho bệnh nhân.
- Layout id: none
- Safety relevance: High: says this is not a medical device. It opens with the unreviewed-placeholder warning, which is to be removed only once the whole sheet is accepted.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:states_heading`

- en-US source: Possible states:
- Current: Các trạng thái có thể có:
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.heading`

- en-US source: Monitoring screen
- Current: Màn hình theo dõi
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.body`

- en-US source: The monitoring screen at start-up, before any signal has been received.
- Current: Màn hình theo dõi khi khởi động, trước khi nhận được tín hiệu.
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.callouts.system-status`

- en-US source: System status, permanently visible.
- Current: Trạng thái hệ thống, luôn hiển thị.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.callouts.sedation-index`

- en-US source: Sedation index.
- Current: Chỉ số an thần.
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.callouts.eeg-dsa`

- en-US source: Density spectral array of the EEG, scrolling over time.
- Current: Ma trận phổ mật độ của EEG, cuộn theo thời gian.
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.callouts.eeg-trace`

- en-US source: Raw EEG waveform.
- Current: Dạng sóng EEG thô.
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.overview.callouts.wall-clock`

- en-US source: Date and time.
- Current: Ngày và giờ.
- Layout id: none
- Safety relevance: Descriptive.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.patient-identifier.heading`

- en-US source: Entering the patient identifier
- Current: Nhập mã bệnh nhân
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.patient-identifier.body`

- en-US source: Click the identifier field, or press Tab, then type. The field accepts at most 16 characters from the approved character set.
- Current: Nhấp vào ô mã, hoặc nhấn Tab, rồi gõ. Ô này nhận tối đa 16 ký tự thuộc bộ ký tự đã phê duyệt.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.patient-identifier.callouts.patient-id-input`

- en-US source: Patient identifier field.
- Current: Ô mã bệnh nhân.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.burst-suppression-alert.heading`

- en-US source: Burst-suppression alert
- Current: Cảnh báo ức chế bùng phát
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.burst-suppression-alert.body`

- en-US source: When burst suppression is detected, the system status changes and stays latched, even after the episode has ended, until it is acknowledged.
- Current: Khi phát hiện ức chế bùng phát, trạng thái hệ thống thay đổi và được giữ nguyên, kể cả sau khi đợt đó đã kết thúc, cho đến khi được xác nhận.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.burst-suppression-alert.callouts.system-status`

- en-US source: Latched alert status.
- Current: Trạng thái cảnh báo được giữ.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.burst-suppression-alert.callouts.ack-button`

- en-US source: Press to acknowledge the alert.
- Current: Nhấn để xác nhận cảnh báo.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.after-acknowledgment.heading`

- en-US source: After acknowledgment
- Current: Sau khi xác nhận
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.after-acknowledgment.body`

- en-US source: Once the alert has been acknowledged and the episode is over, the system status returns to nominal.
- Current: Khi cảnh báo đã được xác nhận và đợt đó đã kết thúc, trạng thái hệ thống trở lại bình thường.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

### `manual:section.after-acknowledgment.callouts.system-status`

- en-US source: System status back to nominal.
- Current: Trạng thái hệ thống trở lại bình thường.
- Layout id: none
- Safety relevance: Instructs the operator about status, acknowledgment or patient identification.
- Verdict:
- Reviewed source:
- Reviewed text:
- Reviewed layout id:
- Proposed correction:
- Reviewer:
- Date:
- Comment:

## Questions for the reviewer

Points noticed while preparing the sheet. They are questions, not findings; nothing was changed.

1. Are `BÌNH THƯỜNG`, `CẢNH BÁO` and `SỰ CỐ` clearly ranked as normal, alert and fault states? Could `BÌNH THƯỜNG` be read as a statement about the patient rather than about the monitor status?
   - Answer:
2. `SỰ CỐ` is shown for burst suppression. Does it suggest a device breakdown rather than a finding in the patient signal? (The en-US source `FAULT` raises the same point.)
   - Answer:
3. Is `XÁC NHẬN`, placed under the patient identifier field, liable to be read as "confirm the identifier" instead of "acknowledge the alert"?
   - Answer:
4. Are `Độ sâu gây mê`, `Chỉ số an thần`, `EEG THÔ`, `ức chế bùng phát` and `Ma trận phổ mật độ` the terms used in anaesthesia practice?
   - Answer:
5. The manual calls the burst-suppression situation `Cảnh báo` while the screen then shows `SỰ CỐ`, not `CẢNH BÁO`. Is that confusing? (The en-US source does the same.)
   - Answer:
