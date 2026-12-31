# Calibration

Choose Desktop or a recently active device. Device calibration uses recent Raw Input activity, excludes the first 50 ms after a device change and requires activity within 100 ms. This is a conservative attribution heuristic. Use only the chosen device. Save the applied Custom profile by name. Stored aggregates include a local device lookup key, estimated DPI when measured and peak observed movement frequency. Hardware paths and stroke coordinates are not saved. Device enumeration may change across reconnections, so check the applied profile.

The optional problem-surface stage extends 25 seconds to 35. Its residual exceedance fraction influences the micro-jump confidence margin. These readings do not raise the reference speed or acceleration ceilings. The four reference stages report directional consistency, median step size and the fast-stage P98. Each selected stage requires at least 30 moving samples.

Open Calibration and start a 25-second session. Use the same surface, mouse settings, and pointer speed you normally use.

| Stage | Duration |
| --- | ---: |
| Slow movement | 5 s |
| Normal movement | 10 s |
| Fast, deliberate sweeps | 5 s |
| Rapid direction changes | 5 s |

The hook forwards movement throughout calibration. Each stage samples motion over time using bounded storage. The analysis estimates the upper plausible speed, acceleration, and prediction residual, measures median timing, and marks unusually high speeds as probable outliers. A recommendation requires samples from all four stages. A low sample count or high outlier count reduces the displayed quality.

Use Apply to Custom to keep the recommended aggregate settings, or Retry to repeat all four stages. Cancel discards the session. Reset measurements discards the session and clears the three calibrated limits in Custom while preserving the selected profile and other tuning. Named copies under Profiles remain unchanged. Calibration saves only aggregate parameters.

The sampler accepts at most one moving report every 5 ms per stage. At 8,000 evenly spaced moving reports per second, a full session retains 5,000 readings from 200,000 reports. The interval shown comes from each retained input report, before downsampling. The completed analysis is reused across page refreshes. A delayed reading that qualifies for the session invalidates it. Changes to the current profile are merged into the recommendation without repeating the statistical analysis.
