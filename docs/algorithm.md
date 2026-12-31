# Movement detection

Plexa Glide evaluates each physical screen-coordinate report before Windows applies it. It calculates displacement, velocity, acceleration, and prediction error from the last forwarded position and the latest accepted velocity. It keeps separate, bounded accepted and observed histories. Anomalous deltas stay out of the accepted velocity model, including when Monitor Only forwards them.

## Raw Input direction

Each relative mouse has a separate directional streak and robust step reference in sensor counts. An unusually large sideways count is recorded even without a desktop callback. A single atomic snapshot conveys the signed dominant axis, receipt time and a lifetime based on the measured report interval. All profiles with intelligent and directional detection enabled can use it after 50 ms of stable device selection and eight aligned reports, outside a drag. Its lifetime is 1.25 times the mean moving interval rounded up to half a millisecond and clamped to 1.5–10 ms. Buffered packets clear the hint because their individual physical timestamps are unknown. The hook never waits for a sensor packet.

The desktop path still requires at least four moving reports, 98.5% straightness, matching direction, at least 20 pixels of perpendicular deviation and eight times the expected step for the additional sparse-history path. Normal history rules apply without this evidence. This is a recent direction estimate, not a device ID for the callback. Suppression requires the existing cursor and safety checks.

When timestamps coincide or the interval is below 25 µs, lateral checks collect up to 24 moving steps. The usual 20 ms window can extend to 96 ms to find eight samples at low rates. Gaps over 20 ms break continuity. Large diagonal breaks require at least 96 pixels, twelve times the largest recent step and at least 70% perpendicular motion. A normal forwarded report ends a rejection streak even when the previous rejection was over 12 ms ago.

On startup, after injected input and after a safety ticket change, the hook queries the current cursor before accepting a large first report. A failed query leaves the report unblocked. Strong and custom settings with score at most 0.70 and displacement at most 40 pixels use a 256 px spatial floor. Other settings use at least 500 px. Strong can catch more short-track jumps but is more sensitive to fast intentional motion. For an otherwise qualified jump of 96–499 pixels, a cursor offset above two pixels requires a score of at least 0.90 and must fit both six pixels and 4% of the corrected distance.

## Corner and off-axis checks

The hook, classifier and cursor audit share a corner eligibility check against the actual monitor bounds, including negative origins. The last pixel lies at right minus one and bottom minus one. Both axes must land within 12 pixels of a corner. The step must reach at least 96 pixels and satisfy the configured displacement floor. Intelligent, teleport and corner detection must all be enabled for this additional path.

For a qualifying destination, an isolated jump exceeds 3.5 times the peak of up to six recent moving steps. A sudden turn can also qualify after three or more consistent steps when the new vector has a cosine below 0.25 against that direction and exceeds 1.5 times the peak. Away from corners the additional turn check requires 3.5 times the peak and the ordinary spatial floor. The detector checks accelerating flicks before applying these rules. A single large first movement can still resemble a deliberate flick.

A screen crossing and a corner impact can carry both reasons. Monitor mode and the independent cursor audit only observe. Hook suppression still requires the actual cursor check, active safety ticket and available rejection budget.

## Evidence and actions

| Path | Evidence and default behavior |
| --- | --- |
| Micro-jumps | The recent accepted direction must be consistent, the candidate must continue along that direction, and its independent axis residual must be unusual. The perpendicular error defaults to 4–40 pixels. The spatial fallback handles reports sharing a timestamp or arriving close together. Its small-error path requires at least eight recent moving reports, at least 99.9% straightness, continued forward motion and a perpendicular residual at least 3.5 times the peak step. It does not divide by unreliable intervals. The micro-jump switch works independently of directional spike detection. The Windows hook bypasses this path during primary, middle, or secondary button drags. |
| Isolated jumps | The recent 80 ms and the profile's sample limit bound median and median absolute deviation estimates. Maximums group correlated speed and distance, acceleration and prediction, and axis and direction measurements before fusion. The path requires strong prediction error and adjusts its threshold during fast motion. |
| Curved sweeps | At intervals of 2–12 ms, a large movement can also qualify when one axis diverges sharply from a constant-acceleration prediction. This path requires comparable report intervals, meaningful motion on the other axis, a speed increase, and a residual well beyond recent prediction errors. It respects the flick veto and the velocity and axis controls. |
| Extreme teleports | A valid baseline and a large spatial discontinuity can qualify after inactivity, simultaneous reports or compressed delivery. A rising sequence of aligned steps protects deliberate flicks. The hook checks the real cursor before suppression. |
| Display transitions and corners | Windows maintains cached monitor rectangles in per-monitor-aware virtual desktop coordinates. A distant boundary crossed in one event can add evidence. A corner destination adds context to a qualifying jump. Position alone never triggers suppression. |
| Jitter and drift | Optional jitter reduction requires several rapid alternating small reports with low net displacement. The detector considers up to 16 reports over 96 ms with gaps up to 12 ms. Oscillation frequency uses the time between the first and last observed steps. Drift monitoring requires at least 12 one-pixel steps, consistent direction and prior instability. Drift is observe-only and cannot increase the burst evidence that triggered it. |
| Bursts and recovery | A timestamp ring counts recent suspects over 20 ms, 100 ms, and 1 s. Two consecutive suppressions, a 12 ms rejection streak, or high short-term burst activity can trigger fail-open recovery. The detector rebuilds its movement reference after rebasing. |

The evidence score is a heuristic. The display refresh path invalidates the current motion context when geometry changes. The accepted history provides the motion prediction and the independent observed history reveals oscillations. A frozen or paused application does not dynamically reposition the cursor or reinject events.

## Closely delivered movement

Intervals below 25 microseconds do not train the velocity model. A jump from the configured spatial floor through 32,768 pixels or a large perpendicular departure after eight aligned steps can qualify. Other short reports pass. Backwards timestamps never qualify. An inconsistent cursor position forces a bypass unless the offset is small compared with a high-confidence, independently confirmed displacement. The hard consecutive limit defaults to 2 (1–4), the rejection timeout to 12 ms (2–24), and the idle reset to 150 ms (40–1,000).

## Adaptation

Movement states use accepted motion, calibrated speed, and a short dwell before changing. The micro-jump window covers 24 ms at high report rates. When fewer than eight moving reports are available, the detector looks back up to 145 ms for a stable direction. It examines at most 192 reports and 24 moving samples. Repeated coordinates count toward elapsed time. A gap longer than 24 ms breaks the reference. A large perpendicular departure requires at least eight moving samples, strong directional consistency and a sharp increase relative to expected movement. The medium window covers up to 80 ms and the long style estimate uses 50 ms buckets over about 1.2 seconds. The long estimate summarizes accepted motion and supplies a typical speed and robust interval bounds. Slow, coherent movement can qualify for micro-jump protection. Fast movement raises the large-jump evidence requirement, and the flick guard uses alignment with accepted velocity and calibration. The default Adaptive profile shares Balanced's starting thresholds and adds a stability-based threshold adjustment. Conservative raises the large-jump threshold, Strong lowers it, and Custom exposes thresholds and history controls.

Surface stability uses a time-decaying estimate informed by extreme residuals, rapid oscillations, and suspicious-event frequency. Warm-up displays insufficient data. In unstable conditions the estimator raises the evidence requirement for marginal micro-jumps by at most 0.05. This conservative adjustment limits feedback from suppression into future scoring. The score describes observed tracking on the current setup.

| Profile | Starting score threshold | Starting large-jump floor |
| --- | ---: | ---: |
| Conservative | 0.92 | 120 px |
| Balanced | 0.80 | 70 px |
| Strong | 0.70 | 40 px |
| Adaptive | 0.80 | 70 px |

The Win32 hook checks that the actual cursor still matches its accepted baseline before returning a rejection. A separate safety ticket invalidates pending rejections when the operating mode, display configuration, or emergency state changes. Processing uses preallocated storage, bounded queues, and a fail-open path. It introduces no intentional buffering.

A single report can match both an intentional correction and a sensor fault. The hook has no future reports at decision time and cannot observe the physical sensor, the moving hand, or an application's intent. Mouse DPI, pointer acceleration, report coalescing, display geometry, and raw-input applications affect what the detector can infer.

## Causal prediction and fusion

The constant-velocity state holds screen x, y and velocity in px/ms. A variable-step transition projects the state and covariance. Recent accepted acceleration drives process noise. A fixed position variance floor keeps the innovation covariance positive. Cholesky solves produce normalized innovation squared and gain. A Joseph covariance update and explicit symmetrization protect the posterior. Preview is separate from commit. An invalid solve resets prediction and passes input through.

A 16 ms direction window and 32 accepted samples support causal Hampel statistics over each velocity component, scalar speed, acceleration, step length, residual magnitude and signed perpendicular displacement. Candidate values never enter their own reference. Axis-specific noise floors guard zero MAD. For movements of at least three pixels, a robust local covariance uses median-centered, downweighted residuals and a diagonal variance floor. The empirical squared Mahalanobis distance and NIS share a single prediction gate. Initial NIS references are 5.991, 9.210 and 13.816. These are statistical reference points only. Direction, calibration, stable motion and independent displacement evidence constrain decisions.

A bounded one-sided CUSUM accumulates sustained innovation, oscillation and bursts. Its 0–16 range limits its influence on the 0–100 stability estimate. Surface change alone cannot suppress input. Ordinary accepted positions are never smoothed. A first motion after idle can be ambiguous, especially after an application moves the cursor. Explicit display and power transitions reset the baseline.
