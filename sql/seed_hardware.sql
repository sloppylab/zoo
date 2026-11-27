-- Popular inference hardware. Dense peak (no sparsity). source_url holds provenance; "ESTIMATE" = not an official dense figure.
-- fp8/fp4 NULL = no native support (physics.py then uses the bf16 peak).
INSERT OR IGNORE INTO hardware (name, vendor, memory_gb, mem_bandwidth_tbs, bf16_tflops, fp8_tflops, fp4_tflops, tdp_watts, source_url) VALUES
 ('A100 80GB',            'NVIDIA', 80,   2.039, 312,  NULL,  NULL,  400,  'NVIDIA A100 datasheet'),
 ('MI300X',               'AMD',    192,  5.3,   1307, 2615,  NULL,  750,  'AMD Instinct MI300X datasheet'),
 ('MI355X',               'AMD',    288,  8.0,   2500, 5000,  10000, 1400, 'AMD Instinct MI355X datasheet'),
 ('RTX 5090',             'NVIDIA', 32,   1.792, 209,  419,   838,   575,  'ESTIMATE: GeForce, fp32-accumulate rate; 5090 spec sheet'),
 ('RTX PRO 6000 Blackwell','NVIDIA',96,   1.792, 500,  1000,  2000,  600,  'ESTIMATE: derived from NVIDIA 4000 AI TOPS (fp4, sparse) -> /2 dense, x1/2 per precision step'),
 ('DGX Spark (GB10)',     'NVIDIA', 128,  0.273, 125,  250,   500,   240,  'ESTIMATE: derived from 1 PFLOP fp4 sparse; NVIDIA DGX Spark spec'),
 ('Mac Studio M3 Ultra 512GB','Apple',512, 0.819, 28,  NULL,  NULL,  270,  'ESTIMATE: 80-core GPU ~28 TFLOPS fp16 shader rate, no neural accelerators; TDP assumed'),
 ('Mac Studio M5 Ultra 512GB','Apple',512, 1.2,   128, NULL,  NULL,  270,  'ESTIMATE: Apple newsroom 2026-08: up to 1.2 TB/s, 80-core GPU, 4.5x peak GPU AI compute vs M3 Ultra (28 x 4.5); TDP assumed'),
 ('B300',                 'NVIDIA', 288,  8.0,   2250, 4500,  15000, 1100, 'vendor spec (from memory, unverified)'),
 ('H20',                  'NVIDIA', 96,   4.0,   148,  296,   NULL,  400,  'vendor spec (from memory, unverified)'),
 ('L40S',                 'NVIDIA', 48,   0.864, 362,  733,   NULL,  350,  'vendor spec (from memory, unverified)'),
 ('L4',                   'NVIDIA', 24,   0.300, 121,  242,   NULL,  72,   'vendor spec (from memory, unverified)'),
 ('RTX 4090',             'NVIDIA', 24,   1.008, 165,  330,   NULL,  450,  'vendor spec (from memory, unverified)'),
 ('RTX 3090',             'NVIDIA', 24,   0.936, 71,   NULL,  NULL,  350,  'vendor spec (from memory, unverified)'),
 ('MI325X',               'AMD',    256,  6.0,   1307, 2615,  NULL,  1000, 'vendor spec (from memory, unverified)'),
 ('Ryzen AI Max+ 395 128GB','AMD',  128,  0.256, 59,   NULL,  NULL,  120,  'ESTIMATE: GPU fp16 rate, unified memory; unverified'),
 ('Gaudi 3',              'Intel',  128,  3.7,   1835, 1835,  NULL,  900,  'vendor spec (from memory, unverified)'),
 ('TPU v6e (Trillium)',   'Google', 32,   1.64,  918,  1836,  NULL,  300,  'vendor spec (from memory, unverified); int8 used as fp8; TDP assumed'),
 ('TPU v7 (Ironwood)',    'Google', 192,  7.37,  2307, 4614,  NULL,  1000, 'vendor spec (from memory, unverified); bf16 = fp8/2; TDP assumed'),
 ('Mac Studio M4 Max 128GB','Apple',128,  0.546, 18,   NULL,  NULL,  140,  'ESTIMATE: 40-core GPU fp16 shader rate; TDP assumed'),
 ('Arc Pro B60',          'Intel',  24,   0.456, 98,   NULL,  NULL,  200,  'ESTIMATE: ~197 INT8 TOPS /2 for fp16 (XMX); unverified'),
 ('Arc B580',             'Intel',  12,   0.456, 117,  NULL,  NULL,  190,  'ESTIMATE: ~233 INT8 TOPS /2 for fp16 (XMX); unverified'),
 ('Arc A770',             'Intel',  16,   0.560, 131,  NULL,  NULL,  225,  'ESTIMATE: ~262 INT8 TOPS /2 for fp16 (XMX); unverified');

-- ── prices (USD, 2026-11). Purchase = new, per device, GPU/computer only (no host server, network, racks). ──
CREATE TABLE IF NOT EXISTS hardware_purchase (
  hardware_id INTEGER REFERENCES hardware, usd REAL NOT NULL, kind TEXT DEFAULT 'list',  -- list|street|estimate
  as_of TEXT, source TEXT, PRIMARY KEY (hardware_id, kind)
);
INSERT OR REPLACE INTO hardware_purchase (hardware_id, usd, kind, as_of, source)
SELECT id, usd, kind, '2026-11', src FROM hardware JOIN (
          SELECT 'Mac Studio M5 Ultra 512GB' n, 22299 usd, 'list' kind, 'MacRumors 2026-10-28: Mac Studio M5 Ultra 512GB, $22,299' src
UNION ALL SELECT 'Mac Studio M4 Max 128GB', 3699, 'estimate', 'launch list price from memory, UNVERIFIED'
UNION ALL SELECT 'DGX Spark (GB10)', 3999, 'list', 'NVIDIA MSRP $3,999 (128GB variant prices reportedly raised since; UNVERIFIED)'
UNION ALL SELECT 'Ryzen AI Max+ 395 128GB', 2000, 'estimate', 'mini-PC/Framework class, UNVERIFIED'
UNION ALL SELECT 'RTX PRO 6000 Blackwell', 8000, 'street', 'range $7k-10k across sources'
UNION ALL SELECT 'RTX 5090', 1999, 'list', 'MSRP, UNVERIFIED street price'
UNION ALL SELECT 'RTX 4090', 1800, 'estimate', 'street, UNVERIFIED'
UNION ALL SELECT 'A100 80GB', 16000, 'street', 'IntuitionLabs guide: $15-17k'
UNION ALL SELECT 'MI300X', 12500, 'street', 'guides: $10-15k'
UNION ALL SELECT 'H100 SXM', 28000, 'street', 'guides: $25-31k'
UNION ALL SELECT 'H200 SXM', 31000, 'street', 'guide: ~$31k'
UNION ALL SELECT 'B200', 40000, 'street', 'guides: $30-50k'
) p ON p.n = hardware.name;

INSERT OR IGNORE INTO hardware_prices (hardware_id, provider, usd_per_hour, as_of, kind, source_url)
SELECT id, prov, usd, '2026-11', 'rental', src FROM hardware JOIN (
          SELECT 'H100 SXM' n, 'Lium (Nov median)' prov, 1.79 usd, 'search 2026-11' src
UNION ALL SELECT 'H200 SXM', 'Beam (lowest on-demand)', 2.09, 'amcompute list'
UNION ALL SELECT 'B200', 'DeepInfra (lowest on-demand)', 3.69, 'amcompute list, Oct'
UNION ALL SELECT 'MI300X', 'DigitalOcean', 1.99, 'DigitalOcean AMD pricing docs'
UNION ALL SELECT 'MI355X', 'Vultr', 2.59, 'single provider, weakest source'
UNION ALL SELECT 'A100 80GB', 'market median (Oct)', 2.75, 'Uvik index'
) p ON p.n = hardware.name;
