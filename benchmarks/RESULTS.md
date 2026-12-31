# Scythe and Blood on Linux x64

Measured [`6ce67f6`](https://github.com/AndrewJones-CyberSec/SCYTHE/commit/6ce67f618b58cd07d913c1f7d8490e38627a9cbf) on INTEL(R) XEON(R) PLATINUM 8573C.
Tools were ScytheC 0.0.1-dev, blood 0.0.28 (#de7e0ab5, store vintage #b6a0044a)
and Debian clang version 19.1.7 (3+b1).

The [method](README.md) describes the checked fixtures, flags and inputs.
Each cell shows the median in milliseconds and the middle 50% of
the samples in brackets. Both tools ran each input in alternating order.
The last column counts paired runs in which Scythe finished first.
Measurements include process launch and console I/O. Small differences
on this shared machine may reflect scheduling and CPU frequency.

## Native execution

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 105.37 [101.67–129.56] | 108.50 [102.46–122.50] | 12/24 |
| game | 124.53 [112.54–138.27] | 133.86 [123.96–146.13] | 17/24 |
| player | 101.05 [95.45–123.39] | 100.01 [94.48–115.07] | 13/24 |
| physics | 277.55 [252.91–309.46] | 240.31 [220.84–262.59] | 4/24 |
| neuron | 180.83 [170.35–208.43] | 191.99 [174.73–226.27] | 14/24 |

## Native execution with ten times the base input

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 2539.34 [2392.83–3240.71] | 2614.99 [2464.90–2771.19] | 4/6 |
| game | 1224.70 [1139.59–1334.35] | 1323.00 [1290.49–1556.58] | 5/6 |
| player | 948.30 [928.42–963.41] | 989.90 [931.20–1023.23] | 4/6 |
| physics | 2565.19 [2515.37–2664.65] | 2362.83 [2276.44–2709.36] | 1/6 |
| neuron | 1992.53 [1731.33–2175.66] | 1881.94 [1683.34–2279.74] | 3/6 |

## Fresh release build through linking

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 140.07 [133.27–150.61] | 3191.30 [3067.91–3283.14] | 6/6 |
| game | 138.03 [128.42–225.83] | 3006.48 [2783.89–3550.25] | 6/6 |
| player | 136.21 [122.89–153.88] | 2871.34 [2767.94–3420.04] | 6/6 |
| physics | 191.53 [141.95–253.80] | 3020.88 [2778.98–3333.54] | 6/6 |
| neuron | 158.39 [130.79–222.39] | 3317.30 [3177.05–4192.52] | 6/6 |

## First test after a fresh build

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 204.68 [136.09–258.14] | 1361.50 [1283.95–1516.72] | 6/6 |
| game | 143.46 [127.87–169.30] | 1375.76 [1207.02–1677.07] | 6/6 |
| player | 131.19 [120.65–147.56] | 1330.68 [1236.68–1426.00] | 6/6 |
| physics | 119.90 [116.06–138.65] | 1307.16 [1188.72–1551.37] | 6/6 |
| neuron | 123.30 [113.36–197.63] | 1333.50 [1252.16–1719.65] | 6/6 |

## Unchanged check

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 2.91 [2.61–4.61] | 26.07 [20.88–34.87] | 6/6 |
| game | 3.25 [2.50–3.81] | 24.44 [18.84–33.41] | 6/6 |
| player | 3.12 [2.98–5.62] | 18.25 [17.11–19.05] | 6/6 |
| physics | 2.78 [2.49–3.02] | 20.26 [17.50–22.14] | 6/6 |
| neuron | 3.74 [2.73–4.66] | 22.17 [19.55–32.22] | 6/6 |

## Check after a one-line edit

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 4.49 [2.22–5.10] | 40.06 [35.47–55.60] | 6/6 |
| game | 2.84 [2.57–4.39] | 34.77 [32.26–39.16] | 6/6 |
| player | 3.29 [2.59–5.13] | 32.62 [31.01–37.39] | 6/6 |
| physics | 2.73 [2.48–9.84] | 32.95 [30.02–40.48] | 6/6 |
| neuron | 3.39 [2.84–5.41] | 34.31 [32.06–44.33] | 6/6 |

## Warm test after restoring the original source

| Program | Scythe (ms) | Blood (ms) | Scythe first |
| --- | ---: | ---: | ---: |
| primes | 4.01 [3.54–7.78] | 56.40 [48.45–65.08] | 6/6 |
| game | 4.12 [2.88–7.43] | 49.47 [44.28–95.13] | 6/6 |
| player | 3.84 [2.89–4.78] | 46.86 [45.95–48.81] | 6/6 |
| physics | 3.66 [2.99–4.71] | 47.57 [44.29–57.75] | 6/6 |
| neuron | 4.69 [3.14–7.53] | 61.75 [59.64–77.94] | 6/6 |

- Scythe reused 30 passing results and executed 0 tests.
- Blood reused 30 passing results and executed 0 tests.

Scythe checks a single file, links a small embedded runtime and has
a limited value model. Blood also maintains project state and checks
ownership. These CLI times include those differences. A cached result
measures the cost of reuse. An executed test also includes code generation
and running the assertion. These programs cannot predict performance
in a large project or a different game.

See [the Player investigation](PLAYER_UNROLL.md) for assembly and a
controlled two-update loop experiment. See [the language comparisons](../docs/blood.md)
for rejected inputs, runtime traps and repair outcomes.
