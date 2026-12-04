# Russian (`ru-RU`) review sheet

**Status: not reviewed.** The strings below are engineering placeholders. No native reader has reviewed them and they are not approved for clinical use.

Read [the instructions](README.md) first. Fill in only the eight review fields at the end of each entry.

## Reviewer record

- Name:
- Qualification (native reader of the language, clinical or technical background):
- Screenshots used (commit):

## On-screen strings

### `STR-HELLO-NOTICE`

- en-US source: Demonstration software only. Not for clinical use or patient monitoring.
- Current: Только демонстрационное ПО. Не использовать в клинических целях и для наблюдения за пациентами.
- Line breaking: wrapped at 320 px
- On screen: hello_world `notice` (Label), box 752x64 px, current text 310 px on 3 line(s)
- Layout id: 88215ea7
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
- Current: Привет, мир!
- Line breaking: single line
- On screen: endoscope_monitor `emergency-halt` (CriticalButton), box 160x72 px, current text 95 px on 1 line(s)
- On screen: hello_world `hello-world-label` (CriticalButton), box 752x48 px, current text 95 px on 1 line(s)
- Layout id: f6a91e28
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
- Current: ПОДТВЕРДИТЬ
- Line breaking: single line
- On screen: class_c_monitor `ack-button` (Button), box 240x64 px, current text 116 px on 1 line(s)
- On screen: endoscope_monitor `freeze` (Button), box 120x72 px, current text 116 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 116 px on 1 line(s)
- Layout id: 082d82ea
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
- Current: ТРЕВОГА
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 70 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 70 px on 1 line(s)
- Layout id: 9e242ca1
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
- Current: ИСХОДНАЯ ЭЭГ
- Line breaking: single line
- On screen: class_c_monitor `eeg-trace-caption` (Label), box 300x20 px, current text 120 px on 1 line(s)
- Layout id: 9a1ed9b4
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
- Current: ОТКАЗ
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 50 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 50 px on 1 line(s)
- Layout id: ae53f6b1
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
- Current: НОРМА
- Line breaking: single line
- On screen: class_c_monitor `system-status` (StatusIndicator), box 200x48 px, current text 57 px on 1 line(s)
- On screen: endoscope_monitor `classifier-state` (StatusIndicator), box 190x72 px, current text 57 px on 1 line(s)
- Layout id: d04531a5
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
- Current: ИД ПАЦИЕНТА
- Line breaking: single line
- On screen: class_c_monitor `patient-id-caption` (Label), box 200x24 px, current text 112 px on 1 line(s)
- On screen: endoscope_monitor `screen-title` (Label), box 338x72 px, current text 112 px on 1 line(s)
- Layout id: 1b4bb0a3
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
- Current: NeuroSense 500 - Глубина анестезии
- Line breaking: single line
- On screen: class_c_monitor `device-title` (Label), box 340x48 px, current text 269 px on 1 line(s)
- Layout id: 934ebf4d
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

Host documentation, never drawn by the device: [the generated manual](../../../generated/manual/class_c_monitor/ru-RU/manual.md) shows it with its pictures. There is no length budget.

### `manual:title`

- en-US source: NeuroSense 500 — User manual (demonstration)
- Current: NeuroSense 500 — Руководство пользователя (демонстрация)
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
- Current: ЧЕРНОВОЙ ПЕРЕВОД, НЕ ПРОВЕРЕННЫЙ НОСИТЕЛЕМ ЯЗЫКА, не для клинического применения (unreviewed engineering placeholder, not approved for clinical use). Это руководство иллюстрирует демонстрационное приложение NeuroSense 500 и создаётся из изображений, формируемых самим приложением. NeuroSense 500 — демонстрация с имитированными сигналами: это не медицинское изделие, и его нельзя применять на пациентах.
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
- Current: Возможные состояния:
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
- Current: Экран мониторинга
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
- Current: Экран мониторинга при запуске, до получения какого-либо сигнала.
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
- Current: Состояние системы, отображается постоянно.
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
- Current: Индекс седации.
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
- Current: Матрица спектральной плотности ЭЭГ, прокручиваемая во времени.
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
- Current: Исходная кривая ЭЭГ.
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
- Current: Дата и время.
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
- Current: Ввод идентификатора пациента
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
- Current: Щёлкните по полю идентификатора или нажмите Tab и введите текст. Поле принимает не более 16 символов из утверждённого набора.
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
- Current: Поле идентификатора пациента.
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
- Current: Тревога подавления вспышек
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
- Current: При обнаружении подавления вспышек состояние системы меняется и сохраняется, даже после окончания эпизода, пока оно не будет подтверждено.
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
- Current: Удерживаемое состояние тревоги.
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
- Current: Нажмите, чтобы подтвердить тревогу.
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
- Current: После подтверждения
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
- Current: Когда тревога подтверждена и эпизод окончен, состояние системы возвращается к норме.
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
- Current: Состояние системы снова в норме.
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

1. Are `НОРМА`, `ТРЕВОГА` and `ОТКАЗ` clearly ranked as normal, alert and fault states?
   - Answer:
2. Could `ОТКАЗ` be read as "refusal", or as a device failure, when it is shown for burst suppression, a finding in the patient signal? (The en-US source `FAULT` raises the second point too.)
   - Answer:
3. Is `ПОДТВЕРДИТЬ`, placed under the patient identifier field, liable to be read as "confirm the identifier" instead of "acknowledge the alert"?
   - Answer:
4. Is `ИД ПАЦИЕНТА` an accepted abbreviation on a medical display?
   - Answer:
5. Are `ИСХОДНАЯ ЭЭГ`, `Индекс седации`, `подавление вспышек` and `Матрица спектральной плотности` the terms used in anaesthesia practice?
   - Answer:
6. The title speaks of depth of anaesthesia and the manual of a sedation index. Is the difference acceptable? (The en-US source does the same.)
   - Answer:
7. The manual calls the burst-suppression situation `Тревога` while the screen then shows `ОТКАЗ`, not `ТРЕВОГА`. Is that confusing? (The en-US source does the same.)
   - Answer:
