# Darter 0.7.0 against robocopy and FastCopy (2026-12-19)

Same machine for every tool: i5-12450H, two NVMe SSDs (C: and D:), Windows 11, antivirus left on.
Tools: Darter 0.7.0 (release build, default settings), robocopy (Windows' own, `/E /MT:8` and `/E /MT:32`),
FastCopy 5.12.1 (`fcp.exe /cmd=Diff`, default settings). Each result was checked with `darter --check`
(xxh3) and a file count on the first and the last round; all runs passed.
9 rounds per scenario, tools alternating, the starting tool rotating every round (`scripts/compare.ps1`).
Times in seconds; lower is better.

## Large files: 3 files x 1 GB (random data)

| Scenario | Tool | Median | Best | Worst | Mean |
|---|---|---:|---:|---:|---:|
| D: to D: (same disk) | Darter | 9.03 | 1.75 | 30.08 | 11.18 |
| | robocopy /MT:8 | 10.86 | 1.77 | 31.25 | 12.08 |
| | robocopy /MT:32 | 12.45 | 1.67 | 24.98 | 10.82 |
| | FastCopy | 14.89 | 5.40 | 21.43 | 13.74 |
| D: to C: (two disks) | Darter | 4.04 | 3.40 | 7.46 | 4.78 |
| | robocopy /MT:8 | 3.33 | 1.46 | 15.50 | 5.40 |
| | robocopy /MT:32 | 3.38 | 1.50 | 5.50 | 3.39 |
| | FastCopy | 5.13 | 3.35 | 13.70 | 6.51 |

## Small files: 100,000 files x 4 KB (391 MB), D: to D:

| Tool | Median | Best | Worst | Mean | Files/s (median) |
|---|---:|---:|---:|---:|---:|
| Darter | 24.74 | 23.51 | 38.23 | 27.11 | 4,042 |
| robocopy /MT:8 | 27.13 | 26.40 | 32.30 | 28.06 | 3,686 |
| robocopy /MT:32 | 23.15 | 22.31 | 32.74 | 24.08 | 4,320 |
| FastCopy | 41.38 | 35.50 | 48.94 | 40.37 | 2,417 |

## How to read this

- **Small files:** this is the most reliable part (tight runs). Darter beats robocopy `/MT:8` by about 9% and FastCopy by about 40% at default settings, but robocopy with `/MT:32` is about 6% faster than Darter.
- **Large files are noisy and not like for like.** The same tool ranges from 1.7 s to 30 s. The 1.5-1.8 s runs are 3 GB written at memory speed: robocopy and FastCopy write through the Windows cache, so they can finish before the data reaches the disk. Darter's large-file engine writes straight to the disk, so its time includes the disk write. Treat the large-file medians as "no clear winner", not as a ranking.
- On two disks robocopy's median is about 0.7 s faster than Darter's; on one disk Darter's median is lower, but the ranges overlap almost completely.
- **TeraCopy was not measured.** Its installer needs administrator approval (machine-wide install), which cannot be given while unattended, and it has no console version that waits for the copy to finish.
- 9 rounds, one machine, antivirus on: results will differ on other hardware.

## Later the same day: 16 workers by default (not in 0.7.0)

Same machine and small file set, D: to D:, Darter with 16 workers by default instead of 8. 7 rounds, the starting tool rotating, same checks, all runs passed.

| Tool | Median | Best | Worst | Mean | Files/s (median) |
|---|---:|---:|---:|---:|---:|
| Darter (16 workers) | 22.35 | 21.63 | 41.80 | 24.96 | 4,474 |
| robocopy /MT:8 | 27.58 | 25.61 | 41.46 | 29.74 | 3,626 |
| robocopy /MT:32 | 22.70 | 21.79 | 33.08 | 23.93 | 4,405 |
| FastCopy | 36.08 | 34.93 | 43.00 | 38.28 | 2,772 |

Darter and robocopy `/MT:32` are now level (the difference is within the run-to-run spread). Darter is about 19% faster than robocopy `/MT:8` and 38% faster than FastCopy. The worker count itself was measured with `scripts/ab.ps1`: 16 beat 8 by 13% on one disk (15 rounds) and on two (11 rounds), and 32 was no faster than 16.
