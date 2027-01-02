# Cuaderno de trabajo: compresión sin pérdida de imágenes FITS

Estado a 2026-12-31. Todo lo medido aquí es reproducible con los scripts de `experiments/fits/` y el crate `fitsq/`.
Hasta la v0.7 el programa se llamaba `fitsq` y estaba en la carpeta `fitsq/`; desde la 1.0 es `fitszip` y está en la raíz. Las secciones antiguas conservan el nombre de entonces. Los archivos del autor (`user/...`) no se publican y aparecen con nombres neutros.
Unidad: bits por píxel (bpp) del archivo comprimido completo, menor es mejor.

## 1. Origen de la idea
- Idea original (curso de Discrete Math / UoPeople): agrupar datos para reutilizar material.
- Fase 1: códec de imágenes genérico (predicción + codificador aritmético). Resultado honesto: con predicción LS por píxel quedó +4,5 % peor que WebP lossless en 18 imágenes genéricas ganando 12 de 18, y +8,5 % peor que JPEG XL. No supera a JPEG XL en general.
- Fase 2: especializarse en FITS y superar a **fpack** (Rice/Hcompress/GZIP de CFITSIO).

**Aviso:** las comparaciones con fpack de las secciones 24 a 27 (muestras públicas) tienen un error: faltaban Rice y Hcompress. Las cifras válidas están en la sección 28.

## 2. Datos de prueba
| Nombre | Origen | Formato |
|---|---|---|
| light1..4 | ASI183MM mono, dataset NGC7635 (mlnoga, GitHub) | 5496x3672, int16 + BZERO 32768, valores múltiplos de 16 |
| flat_L | idem | gcd=1 |
| Nikon Arp316 | dataset Arp316 (GitHub), raw Nikon D7200 convertido a FITS Bayer | 6016x4016, 14 bits en 16 |
Pendiente y decisivo: archivos propios del autor (NINA/ASIAIR).

## 3. Línea base fpack (vía astropy CompImageHDU, no el binario; round trip no verificado)
| Archivo | Rice | Hcompress | GZIP_2 |
|---|---|---|---|
| mono light1 | 9,750 | 6,721 | 6,913 |
| mono light4 | 9,278 | 6,297 | n/d |
| Nikon light1 | 9,306 | 8,223 | 8,314 |
Con preprocesado manual (dividir entre 16): Rice 5,750 / Hcompress 5,563 (light1), 5,280 / 5,191 (light4).
Con planos Bayer separados a mano (Nikon): Rice 6,997 / Hcompress 6,767.

## 4. Hallazgos que explican casi todo el ahorro
1. **Factor común**: la ASI183 guarda 12 bits en 16, todos los valores son múltiplos de 16. Rice guarda 4 bits inútiles por píxel. Quitar el factor: JPEG-LS pasa de 9,364 a 5,387.
2. **Separar planos Bayer** (Nikon): JPEG-LS mosaico 8,919 -> 4 planos 6,598.
3. Las imágenes están dominadas por ruido; suelo estimado (gaussiano, Pence 2009): Nikon 6,2; mono 4,98. Queda poco margen.
4. Correlación del ruido entre fotogramas ~0,037: ahorro por reutilizar entre fotogramas ~0,001 bpp. **Descartada** la idea de "reutilizar material entre fotogramas".
5. Bit menos significativo con paridad 50 % en Nikon: no hay bits sin usar. **Falso (corregido en la sección 20):** la paridad es uniforme, pero 1 de cada 4 o 5 valores no aparece nunca.

## 5. Exploración de trucos (estimación de entropía estática, mono light1 tras /16)
| Variante | bpp |
|---|---|
| MED (como JPEG-LS) sin contexto | 5,559 |
| LS 12 vecinos, ajuste por mínimos cuadrados | 5,295 |
| LS 12 vecinos, **ajuste robusto L1 (IRLS)** | 5,102 |
| + contexto por nivel de brillo predicho (32 niveles) | 5,053 |
| + energía de error vecina y signos | 5,050 |
Lecciones: (a) el ajuste MSE se deja arrastrar por las estrellas, el robusto L1 gana 3,6 %; (b) el contexto por brillo captura que el ruido depende de la señal (Poisson); (c) más contexto casi no aporta.
Nikon (4 planos): LS 12 vecinos + contexto 32 niveles = 6,286 de media; añadiendo 14 vecinos de otros colores: 6,252 (-0,5 %). Suelo 6,177.

## 6. Prototipo en Rust `fitsq` v0.1 (resultado real, con round trip bit a bit)
Diseño: XOR 0x8000 -> quitar factor común y desplazamiento -> separar planos Bayer si hay BAYERPAT -> predictor lineal de 12 vecinos con pesos ajustados por L1 (aritmética entera, determinista) -> residuo binarizado (clase de magnitud unaria + 2 bits de mantisa modelados + signo) con codificador de rango binario y contextos nivel(16) x energía(8). Cabecera y cola FITS se guardan tal cual (zlib).
| Archivo | fitsq v0.1 | JPEG-LS+gcd (fitszip fast) | Hcompress prepro | Rice (fpack por defecto) | Tiempo comp/descomp |
|---|---|---|---|---|---|
| mono light1 | **5,134** | 5,387 | 5,563 | 9,750 | 2,0 s / 1,6 s |
| mono light4 | **4,693** | 4,922 | 5,191 | 9,278 | 2,8 s / 1,5 s |
| mono flat_L | 9,170 | 9,334 | 9,423 | 9,757 | 3,3 s / 2,5 s |
| Nikon (Session2 #1) | 6,365 | 6,560 (JPEG-LS planos) | 6,767 (planos, Session1 #1) | 6,997 (planos, Session1 #1) | 1,9 s / 1,2 s |
Round trip: OK en los 4 archivos (comparación byte a byte dentro de `fitsq t`).
Ahorro de light1 vs Rice por defecto -47 %, vs Hcompress con preprocesado manual -7,7 %, vs JPEG-LS -4,7 %.
En Nikon aún pierde ~0,8 % frente a JPEG XL e7 en planos (6,317, mismo fotograma; corregido el 2026-12-31, ver sección 10).

## 7. Búsqueda de alternativas a fpack (breve)
No se encontró una herramienta lista que combine separación Bayer + factor común + predicción moderna con reconstrucción exacta de FITS. XISF (PixInsight/KStars) usa zlib/lz4/zstd con byte shuffle, genéricos. La literatura (Maireles-González 2022; AstroCompress ICLR 2025) ya muestra que JPEG-LS/JPEG XL superan a Rice. Es una búsqueda breve, no prueba de ausencia.

## 8. Limitaciones conocidas (honestidad para el paper)
- Solo 2 cámaras probadas, 1 fotograma Nikon, datos de Nikon son conversiones de raw.
- fpack medido con astropy, no con el binario fpack.
- Solo BITPIX=16, NAXIS=2 de una HDU; otros tipos usan zlib genérico (sin optimizar).
- Formato propio: solo `fitsq` lo lee.
- Estimaciones estáticas de entropía son optimistas; las cifras de la sección 6 son reales.

## 9. Pendiente
1. Probar con FITS propios del autor (luz, dark, bias, flat, float32 apilados).
2. Nikon: añadir taps de otros colores, más contextos, mezcla de 2 predictores.
3. float32 (apilados/calibrados): fpack solo puede comprimirlos sin pérdida un 10-30 %. Probar separación de bytes + predicción.
4. Interfaz: biblioteca Rust + CLI hecha; falta empaquetar para GUI/plugins (C ABI o PyO3).
5. Comparar con el binario fpack real y con funpack para verificar round trip del lado fpack.

## 10. Trabajo en Windows, 2026-12-31: reproducción de la v0.1
Entorno: Windows 11, 4 hilos lógicos, Rust 1.100.1, flate2 1.2.0, Python 3.14.3, astropy 8.0.3, imagecodecs 2026.11.11.
Las 4 mediciones de la sección 6 se repiten **exactas** con la v0.1: 5,134 / 4,693 / 9,170 / 6,365 bpp, round trip OK. Tiempos comp/descomp: 2,1/1,7 s, 2,0/1,6 s, 3,0/2,6 s, 2,0/1,0 s.
Correcciones a la sección 6: en Nikon Session2 #1, JPEG-LS en planos da 6,560 (el 6,598 era de Session1 #1, igual que las cifras de Rice y Hcompress en planos), y el 6,317 de JPEG XL e7 es del mismo fotograma, no de otro.

> Las comparaciones con fpack de las secciones 11, 12 y 14 usan astropy. **La línea base válida es la de la sección 15**, con el programa real.

## 11. FITS propios del autor (16 bits): la v0.1 perdía contra fpack
16 archivos de NINA, Bayer, de dos cámaras: SVBONY SV405CC (4144x2822) y ATR585C (3840x2160). Scripts: `experiments/fits/inventory.py`, `lattice.py`, `bench_all.py`. Resultados crudos: `results/user16.json` (v0.1) y `results/v02_all16.json` (v0.2).

**Fallo encontrado:** la v0.1 perdía contra el mejor fpack (GZIP_2) en los 4 lights (+5 a +7 %), los 6 darks (+10 a +44 %) y 1 de los 4 biases (+41 %).
**Causa:** la SV405CC guarda múltiplos de 4 y la ATR585C múltiplos de 16 (menos en un bias de 2025, que usa todos los valores), pero entre 6 y 822 píxeles por archivo se salen de la retícula, y el mcd exacto da 1. Varios de esos píxeles valen justo la media de sus 4 vecinos del mismo color (384, 384, 400, 384 -> 388), otros no. Hipótesis sin confirmar: corrección de píxeles defectuosos en la cámara o el driver.
**Arreglo (v0.2):** elegir la retícula v = c + g*k dominante (g hasta 256, máximo 1 % de excepciones, compensando bits ahorrados contra coste de la lista) y guardar los píxeles que no encajan como lista (posición, diferencia). Formato `FQ02`; la v0.2 sigue leyendo `FQ01` (comprobado). Tests en `fitsq/src/lib.rs`.

Cifras en bpp del archivo completo. fpack vía astropy sobre el archivo sin preprocesar, round trip verificado. JPEG-LS y JPEG XL reciben la misma retícula y los mismos planos Bayer, sin contar cabecera ni excepciones (les favorece un poco).
| Archivo | Cámara | g / excepciones | v0.1 | v0.2 | Rice | Hcompress | GZIP_2 | JPEG-LS prep | JXL e7 prep | v0.2 vs mejor fpack | v0.2 vs JXL |
|---|---|---|---|---|---|---|---|---|---|---|---|
| LIGHT light_01 | SV405CC | 4 / 658 | 8,078 | **6,052** | 11,175 | 8,109 | 7,605 | 6,266 | 6,395 | -20,4 % | -5,4 % |
| LIGHT light_02 | SV405CC | 4 / 669 | 8,081 | **6,060** | 11,222 | 8,168 | 7,688 | 6,279 | 6,405 | -21,2 % | -5,4 % |
| LIGHT light_03 | SV405CC | 4 / 599 | 8,032 | **6,005** | 11,135 | 8,117 | 7,502 | 6,213 | 6,342 | -20,0 % | -5,3 % |
| LIGHT light_04 | SV405CC | 4 / 822 | 8,362 | **6,336** | 11,898 | 8,631 | 7,961 | 6,545 | 6,679 | -20,4 % | -5,1 % |
| FLAT flat_01 | SV405CC | 4 / 0 | 8,827 | **8,827** | 16,150 | 11,394 | 11,535 | 9,000 | 9,225 | -22,5 % | -4,3 % |
| FLAT flat_02 | SV405CC | 4 / 6 | 10,732 | **8,724** | 16,150 | 11,813 | 11,445 | 8,905 | 9,123 | -23,8 % | -4,4 % |
| DARK dark_01 | ATR585C | 16 / 475 | 5,015 | **2,563** | 7,325 | 4,372 | 3,489 | 3,005 | 2,815 | -26,5 % | -9,0 % |
| DARK dark_02 | ATR585C | 16 / 472 | 5,429 | **2,880** | 7,675 | 4,786 | 3,942 | 3,435 | 3,146 | -26,9 % | -8,5 % |
| DARK dark_03 | ATR585C | 16 / 500 | 4,759 | **2,436** | 7,192 | 4,200 | 3,333 | 2,870 | 2,688 | -26,9 % | -9,4 % |
| DARK dark_04 | SV405CC | 4 / 213 | 4,824 | **3,597** | 6,238 | 5,221 | 4,378 | 3,945 | 3,750 | -17,8 % | -4,1 % |
| DARK dark_05 | SV405CC | 4 / 541 | 5,545 | **4,093** | 6,766 | 5,920 | 4,827 | 4,510 | 4,239 | -15,2 % | -3,4 % |
| DARK dark_06 | SV405CC | 4 / 770 | 5,969 | **4,367** | 7,063 | 6,242 | 5,097 | 4,824 | 4,523 | -14,3 % | -3,4 % |
| BIAS bias_01 | ATR585C | 1 / 0 | 3,290 | **3,290** | 3,978 | 3,886 | 5,692 | 3,677 | 3,469 | -15,3 % | -5,2 % |
| BIAS bias_02 | ATR585C | 16 / 454 | 4,142 | **2,098** | 6,853 | 3,747 | 2,936 | 2,564 | 2,339 | -28,5 % | -10,3 % |
| BIAS bias_03 | SV405CC | 4 / 0 | 3,127 | **3,127** | 5,782 | 4,516 | 3,934 | 3,492 | 3,288 | -20,5 % | -4,9 % |
| BIAS bias_04 | SV405CC | 4 / 0 | 3,247 | **3,247** | 5,895 | 4,646 | 4,051 | 3,612 | 3,415 | -19,8 % | -4,9 % |

Round trip sha256 OK en los 16 más los 4 públicos, que no cambian con la v0.2. Light de 11,7 MP: 1,4 s comprimir, 0,6 s descomprimir.
Lectura: supera el objetivo del 15 % en los 4 lights (-20,0 a -21,2 %). El caso más flojo es el dark de 300 s (-14,3 %). También gana a JPEG XL e7 en los 16; de lo medido solo pierde en Nikon (+0,8 %).

## 12. Línea base float32 (apilados y finales de Siril)
Script `float_baseline.py`, resultados en `results/float_baseline.txt`. Recorte central de 1500x1500x3, salvo donde se indica; bpp sobre 32. Round trip OK en fpack y zstd; "dif. entera" es solo tamaño.
| Archivo | fpack GZIP_2 (q0) | zstd 9 + shuffle | dif. entera horizontal + shuffle + zstd 9 |
|---|---|---|---|
| Flaming Star, drizzle 2x | 23,177 | 20,851 | 20,874 |
| M34, drizzle 1,5x | 23,310 | 21,169 | 21,182 |
| NGC 1893, drizzle 1,5x | 22,723 | 20,294 | 20,162 |
| Sh2-240, drizzle 1x | 23,371 | 21,277 | 21,331 |
| Sh2-240, **archivo entero** | 23,023 | 21,373 | 21,322 |
| final_01 (editado) | 24,071 | 22,023 | 21,025 |
| final_02 (editado) | 24,003 | 21,692 | 19,977 |
- Los bits bajos de la mantisa de los apilados parecen aleatorios (LSB a cero ~50 %, 8 bits bajos a cero ~0,39 % = 1/256): no se ve una retícula k/N aprovechable. Es ruido que hay que guardar.
- Excepción: `final_02` tiene el LSB a cero en el 96,6 % de los valores. Sin investigar.
- En el momento de esta medición (v0.2) `fitsq` no optimizaba float32; ver sección 14.

## 13. Limitaciones de esta tanda
- fpack sigue medido con astropy, no con el binario.
- Los scripts `extra.py` y `fl.py` tienen las rutas adaptadas, pero no se han vuelto a ejecutar.
- 4 lights de una sola cámara a color; no hay lights de la ATR585C.

## 14. Modo float32, `fitsq` v0.3 (2026-12-31)
**Exploración** (`exp_float.py`, recorte central 800x800x3, coste estático optimista, bpp; crudo en `results/exp_float.txt`):
| Archivo | vecino W | 12 vecinos | 24 vecinos | 24 + canales previos 3x3 (RGB) | ídem 5x5 (GRB) |
|---|---|---|---|---|---|
| Flaming Star | 20,446 | 19,794 | 19,774 | 19,770 | 19,768 |
| M34 | 20,820 | 20,516 | 20,526 | 20,528 | 20,508 |
| NGC 1893 | 19,630 | 19,176 | 19,175 | 19,141 | 19,137 |
| Sh2-240 | 20,864 | 20,499 | 20,500 | 20,493 | 20,476 |
| final_01 | 20,938 | 20,295 | 20,272 | 18,133 | 18,065 |
| final_02 | 20,427 | 19,682 | 19,561 | 18,699 | 18,646 |
- En los apilados, los otros canales no ayudan (como mucho 0,04 bpp); en los finales editados ahorran entre 0,9 y 2,2 bpp.
- Pasar de 12 a 24 vecinos o de 3x3 a 5x5 casi no aporta. El orden de canales (RGB o GRB) da igual.
- El LSB raro de `final_02`: en el recorte, el 100 % de los valores son múltiplos de 2^-24; en `final_01`, el 97 % de 2^-26 y el 100 % de 2^-28. Los píxeles oscuros guardan bits de mantisa que siempre son cero. El origen (qué programa lo produce) no está comprobado.

**Diseño** (`fitsq/src/float.rs`, modo 2 dentro de `FQ02`; las versiones anteriores no leen este modo):
1. Correspondencia monótona float -> entero con paso max(ulp, 2^-e), con e el mínimo exacto para el archivo.
2. Bandas de ~512 filas independientes, en paralelo; pesos ajustados por banda (IRLS-L1, 30 000 muestras).
3. 24 vecinos del mismo plano + 9 de cada uno de los 2 planos previos, solo si mejoran la estimación. Predicción en f64 con orden fijo de operaciones.
4. Residuo entero: clase de magnitud (árbol de 6 bits, contexto = energía de vecinos en cuartos de octava x 8 niveles), 2 bits de mantisa modelados, signo modelado, resto en un flujo de bits crudo.
5. NaN, infinitos y -0,0 van a una lista aparte. El primer diseño codificaba los NaN en el flujo principal y ocupaban demasiado; lo detectó un test.

**Resultado, archivos enteros** (MB / bpp). fpack = GZIP_2 sin cuantizar vía astropy, round trip comprobado; crudo en `results/v03_float.json`:
| Archivo | Original MB | fpack GZIP_2 | fitsq v0.3 | vs fpack | comp / descomp |
|---|---|---|---|---|---|
| stack_01 | 621 | 436 / 22,468 | 391 / **20,154** | -10,3 % | 13,3 / 9,9 s |
| Sh2_240 | 150 | 108 / 23,023 | 97 / **20,714** | -10,0 % | 4,3 / 2,5 s |
| M_34 | 331 | 238 / 23,013 | 213 / **20,555** | -10,7 % | 7,7 / 4,5 s |
| final_01.fit | 504 | 365 / 23,150 | 281 / **17,806** | -23,1 % | 11,5 / 8,1 s |
| final_02.fit | 398 | 286 / 22,973 | 213 / **17,145** | -25,4 % | 10,4 / 6,8 s |
| stack_03 | 345 | 234 / 21,678 | 209 / **19,426** | -10,4 % | 9,2 / 5,8 s |

Total: 2349 MB -> fpack 1666 MB -> fitsq 1404 MB (-15,7 % frente a fpack).
Round trip OK en los 6 dentro de `fitsq t`; en Flaming Star, además, sha256 del archivo reconstruido en otro proceso. 7 tests (patrones de bits arbitrarios, NaN, infinitos, -0,0, subnormales, tamaños mínimos).
Los 16 bits no cambian: light 2026-12-31 y mono light1 dan los mismos tamaños que en la v0.2.

**Corrección (sección 15):** con `fpack -g2 -w -q 0` real, la ventaja en apilados es solo del 4-5 % y en finales del 19 %.

**Lectura honesta (frente a GZIP_2 por filas de astropy):** en apilados la mejora es del 10-11 %, menos que el 12-16 % que sugería la estimación sobre recortes. Los finales editados mejoran 23-25 %. En Sh2-240 entero, zstd 9 + shuffle daba 21,373 bpp: la ventaja sobre él es solo del 3,1 %.
**Pendiente:** todos los float32 son de la misma cámara y de Siril 1.4.4; no se ha probado la reproducibilidad de la predicción en otra arquitectura; máximo NAXIS=3 en la HDU primaria.

## 15. Línea base con el fpack real (2026-12-31)
fpack/funpack 1.7.0 con CFITSIO 4.8.0, compilados con Visual Studio 2022 (x64) y zlib 1.3.1 estático, sin curl.
Fuentes: `cfitsio_latest.tar.gz` de HEASARC (sha256 eaf067d2...) y `zlib-1.3.1.tar.gz` de madler/zlib (sha256 9a93b2b7...). Binarios en `tools/` (fuera de git).
Script `bench_fpack.py`; crudo en `results/fpack_real16.json` y `results/fpack_real_float.json`. Opción `-C` en todos (no tocar checksums).
**Round trip de fpack verificado** con funpack: archivo completo idéntico (sha256) en los 26 archivos y todos los métodos. fitsq también, a través de archivos y procesos separados.

### 16 bits (bpp; en negrita, el mejor fpack de cada archivo)
| Archivo | rice(default) | hcomp | gzip1 | gzip2 | gzip2 whole | fitsq v0.3 | vs mejor fpack |
|---|---|---|---|---|---|---|---|
| lights light_01 | 11,179 | 8,113 | 9,362 | 8,275 | **7,719** | 6,052 | -21,6 % |
| lights light_02 | 11,226 | 8,172 | 9,376 | 8,361 | **7,804** | 6,060 | -22,3 % |
| lights light_03 | 11,139 | 8,121 | 9,274 | 8,168 | **7,652** | 6,005 | -21,5 % |
| lights light_04 | 11,902 | 8,635 | 9,618 | 8,612 | **8,021** | 6,336 | -21,0 % |
| darks dark_01 | 7,328 | 4,375 | 4,764 | 3,683 | **3,478** | 2,563 | -26,3 % |
| darks dark_02 | 7,678 | 4,789 | 5,208 | 4,208 | **3,964** | 2,880 | -27,3 % |
| darks dark_03 | 7,194 | 4,203 | 4,606 | 3,533 | **3,328** | 2,436 | -26,8 % |
| darks dark_04 | 6,240 | 5,223 | 5,520 | 4,474 | **4,295** | 3,597 | -16,3 % |
| darks dark_05 | 6,768 | 5,922 | 6,137 | 4,957 | **4,795** | 4,093 | -14,6 % |
| darks dark_06 | 7,065 | 6,243 | 6,492 | 5,292 | **5,134** | 4,367 | -15,0 % |
| flats flat_01 | 16,153 | 11,397 | 12,406 | 11,571 | **10,489** | 8,827 | -15,8 % |
| flats flat_02 | 16,153 | 11,817 | 12,428 | 11,484 | **10,428** | 8,724 | -16,3 % |
| biases bias_01 | 3,981 | **3,889** | 5,836 | 6,325 | 5,747 | 3,290 | -15,4 % |
| biases bias_02 | 6,856 | 3,750 | 4,178 | 3,186 | **2,989** | 2,098 | -29,8 % |
| biases bias_03 | 5,784 | 4,518 | 4,969 | 4,029 | **3,858** | 3,127 | -18,9 % |
| biases bias_04 | 5,897 | 4,648 | 5,111 | 4,133 | **3,968** | 3,247 | -18,2 % |
| light1.fits | 9,751 | **6,722** | 7,626 | 7,440 | 6,743 | 5,134 | -23,6 % |
| light4.fits | 9,279 | **6,298** | 7,207 | 7,039 | 6,372 | 4,693 | -25,5 % |
| flat_L.fits | 9,758 | **9,424** | 12,566 | 11,190 | 10,323 | 9,170 | -2,7 % |
| Arp316_Session2_CFA_00001. | 9,511 | **8,031** | 9,745 | 8,667 | 8,433 | 6,365 | -20,7 % |

### float32 (bpp de 32; siempre `-q 0`, sin pérdida)
| Archivo | gzip1 | gzip2 | gzip2 whole | fitsq v0.3 | vs mejor fpack |
|---|---|---|---|---|---|
| stack_01 | 26,142 | 22,517 | **21,256** | 20,154 | -5,2 % |
| stack_02 | 26,428 | 23,065 | **21,582** | 20,555 | -4,8 % |
| stack_03 | 25,418 | 21,756 | **20,407** | 19,426 | -4,8 % |
| stack_04 | 26,375 | 23,078 | **21,648** | 20,714 | -4,3 % |
| final_01.fit | 27,252 | 23,308 | **22,080** | 17,806 | -19,4 % |
| final_02.fit | 26,750 | 23,032 | **21,310** | 17,146 | -19,5 % |

### Totales (MB)
| Grupo | Original | Mejor fpack por archivo | fitsq | Diferencia |
|---|---|---|---|---|
| 16 bits del autor (16) | 340 | 127 | 102 | -19,4 % |
| float32 del autor (6) | 2349 | 1570 | 1404 | -10,6 % |
| Todo lo del autor (22) | 2689 | 1697 | 1506 | -11,2 % |

### Qué cambia respecto a astropy
- Rice y Hcompress coinciden con astropy (diferencias de ~0,004 bpp).
- Faltaba la opción `-w` (imagen entera como un solo bloque), que con GZIP_2 es la mejor de fpack en 15 de los 16 archivos de 16 bits del autor y en los 6 float32. No es la opción por defecto; se toma como rival por ser la comparación más exigente.
- Con ella, la ventaja baja en flats (de 22-24 % a 16 %), en apilados (de 10-11 % a 4-5 %) y en finales (de 23-25 % a 19 %).
- En GZIP_2 por filas, fpack real da archivos algo mayores que astropy (hasta 0,67 bpp en 16 bits). Causa sin investigar.

### Objetivos acordados
- Al menos 15 % en light frames: cumplido en los 7 medidos (-20,7 a -25,5 %).
- Al menos 5 % en otros casos: cumplido en darks, biases, flats del autor y finales. **No cumplido** en el flat mono (-2,7 %) ni en 3 de los 4 apilados (-4,3 a -4,8 %; el cuarto, -5,2 %).
- Los tiempos del JSON son orientativos: se midieron 2 o 3 archivos a la vez.

## 16. Integridad del formato, `fitsq` v0.4 (2026-12-31)
**Problema:** los formatos `FQ01` y `FQ02` no llevaban suma de verificación: un `.fq` dañado podía dar una imagen incorrecta sin aviso o cerrar el programa. Además, `fitsq c` escribía el resultado antes de verificarlo y no devolvía código de error si el round trip fallaba.
**Formato nuevo `FSQ3`:** firma, modo, cuerpo (igual que en la v0.3) y 44 bytes finales: SHA-256 del archivo original (32), longitud original (8) y CRC-32 de todo lo anterior (4).
- El CRC-32 se comprueba antes de interpretar nada; el SHA-256, después de descomprimir. El segundo detectaría también un error del propio descompresor.
- El SHA-256 es el del FITS original sin comprimir, comparable con `sha256sum`. Si la entrada es `.gz`, es el del contenido descomprimido.
- **Fallo encontrado por un test:** la primera firma elegida fue `FQ03`. Un solo bit dañado la convertía en `FQ02` y el archivo se leía como formato antiguo, sin verificar. `FSQ3` difiere de las antiguas en 3 bytes.
- Los archivos `FQ01` y `FQ02` se siguen leyendo, con aviso de que no se puede verificar su integridad.

**CLI:** orden nueva `fitsq v archivo.fq` (verifica sin escribir); `c` solo escribe si el round trip es correcto; `d` no escribe nada si hay daño; escritura en archivo temporal y renombrado; rechaza que entrada y salida sean el mismo archivo; código de salida distinto de cero en cualquier error.

**Pruebas:**
- 10 tests. Uno altera 2 bits distintos de cada byte y corta el archivo en cada posición posible, en 3 archivos pequeños: todo detectado.
- `test_damage.py`: 90 daños en un light real (30 de un bit, 30 truncados, 30 con 4096 bytes a cero): 90 rechazados, ningún archivo escrito.
- `roundtrip_all.sh`: los 26 archivos (20 de 16 bits y 6 float32), verificados en un proceso aparte; el SHA-256 coincide con el de `sha256sum`. Resultado en `results/v04_roundtrip.txt`.
- Coste: exactamente 44 bytes por archivo respecto a la v0.3. Sh2-240 (150 MB): 4,1-4,5 s / 2,5-2,8 s, sin cambio apreciable (v0.3: 4,3 / 2,5 s).

**Límites:** detecta daños, no los repara; un archivo dañado se pierde entero, así que no sustituye a una copia de seguridad. No está pensado contra archivos manipulados a propósito.
**Dependencia nueva:** `sha2` 0.10.

## 17. Alcance y referencia con Zstandard (2026-12-31)
Alcance: solo el compresor, integrable en otros programas; sin interfaz ni modo por carpetas. Referencia adicional: Zstandard nivel 6, habitual en programas de archivo.
22 archivos del autor, zstd 6 por archivo (`zstd6.py`, `results/zstd6.txt`; no es el `.tar.zst` completo): 2033 MB frente a 1506 MB de fitsq v0.4 (-25,9 %).

## 18. Exploración para 16 bits: motor float32 y mezcla de probabilidades (2026-12-31)
**Motor float32 aplicado a enteros** (`examples/int_as_float.rs`, archivos enteros, tamaño del flujo sin cabecera): lights -1,0 a -1,1 %, dark 300 s -2,5 %, flat mono -1,1 %, pero empeora el dark de la ATR585C (+1,8 %) y mono light1 (+0,4 %). Predecir entre colores Bayer no aporta en los archivos del autor (como mucho 0,001 bpp); en Nikon, 0,013 bpp.

**Mezcla logística** (`examples/mix.rs`): coste ideal adaptativo (-log2 p, sin codificador real ni cabeceras) sobre la mitad de las bandas de cada archivo. bpp; v0.4 medida en las mismas bandas:
| Archivo | v0.4 | 24 vecinos, 1 contexto | 24 vecinos, mezcla de 5 | vecinos hasta radio 5, mezcla | media de ambos, mezcla | mejor vs v0.4 |
|---|---|---|---|---|---|---|
| light SV405CC 2026-12-31 | 6,344 | 6,208 | 6,179 | 6,180 | 6,178 | -2,6 % |
| dark ATR585C 90 s | 2,558 | 2,536 | 2,528 | 2,528 | 2,528 | -1,2 % |
| dark SV405CC 300 s | 4,375 | 4,206 | 4,158 | 4,156 | 4,155 | -5,0 % |
| flat SV405CC 2026-12-19 | 8,744 | 8,619 | 8,606 | 8,597 | 8,599 | -1,7 % |
| bias ATR585C 2025 | 3,287 | 3,179 | 3,170 | 3,170 | 3,170 | -3,6 % |
| flat mono | 9,180 | 9,056 | 9,027 | 8,986 | 8,994 | -2,1 % |
| light1 mono | 5,133 | 5,103 | 5,043 | 5,044 | 5,043 | -1,8 % |
| Nikon Session2 #1 | 6,373 | 6,336 | 6,271 | 6,259 | 6,258 | -1,8 % |
- La mayor parte de la ganancia viene de usar la parte fraccionaria de la predicción y contextos de energía más finos (columna de 1 contexto). La mezcla añade entre 0,1 y 1,2 % más.
- Más vecinos ayudan en flats (0,1-0,5 %) y en Nikon (0,2 %). Promediar los dos predictores no aporta: **descartado**.
- Es una estimación optimista: falta implementarlo con aritmética entera y codificador real.

## 19. Búsqueda en arXiv (2026-12-31)
Consultas a la API de arXiv y dos búsquedas web; no es una revisión exhaustiva.
- **AstroCompress** (arXiv 2506.08306, 2025; leída solo la primera parte). Compara 7 métodos en imágenes astronómicas de 16 bits. De su tabla 1: los modelos neuronales prácticos solo superan a JPEG XL (esfuerzo máximo) en Keck (2,08 frente a 2,01) y JWST-2D (1,44 frente a 1,38). El modelo de difusión VDM llega más lejos en LCO (3,64 frente a 2,98), pero tarda de minutos a horas por imagen (tiempos tomados de un resumen automático, sin comprobar). Dice que la mayoría de los bits se gastan en píxeles de ruido.
- **Pence, Seaman y White** (arXiv 0903.2140, 2009; resumen): ruido incompresible = log2(sigma*sqrt(12)) bits por píxel; Rice alcanza el 75-90 % de lo ideal. Fórmula útil para medir nuestra distancia al suelo (con entropía gaussiana, el término es log2(sigma*4,13)).
- **Linear and Geometric Mixtures** (arXiv 1302.2820, 2013; solo el título): apoyo teórico posible para la mezcla. Por leer.
- **HPAC** (arXiv 2511.10991, 2025; resumen): red autorregresiva con ajuste por imagen; no elegida por necesitar un modelo preentrenado.
- Fuera de arXiv, conocidos solo por resultados de búsqueda: Vanilc (2016; estima la varianza del error y la distribución completa, admite 16 bits) y Extended Multi-WLS (Entropy 2020; cascada de predictores). No se pudieron abrir. Por leer.
- No se encontró un trabajo que combine retícula con excepciones, planos Bayer y mezcla de contextos para FITS. No prueba que no exista.

## 20. `fitsq` v0.5: códec nuevo para 16 bits (2026-12-31)
**Diseño** (`fitsq/src/int16.rs`, modo 3 dentro de `FSQ3`):
1. Retícula con excepciones y planos Bayer, como en la v0.4.
2. **Valores imposibles:** se eliminan los códigos que no aparecen nunca aunque sus vecinos sean frecuentes (media de al menos 8 apariciones en los 8 códigos de cada lado). Renumeración que conserva el orden; la lista de huecos va comprimida.
3. Bandas de ~512 filas en paralelo; predictor de 44 vecinos (medio disco de radio 5), pesos IRLS-L1 por banda, predicción con 6 bits fraccionarios.
4. Binarización alrededor del entero inferior a la predicción: lado, clase de magnitud, 2 bits de mantisa; el resto, crudo.
5. Cada bit se codifica con la mezcla logística de 4 probabilidades adaptativas (error cercano + fracción, brillo, error amplio + fracción, brillo x error amplio).
6. Reproducible entre máquinas: solo enteros y sumas/productos IEEE en orden fijo; las tablas logísticas no usan la biblioteca matemática y un test comprueba su huella. No se ha probado en otra arquitectura.

**Resultado** (bpp del archivo completo; fpack = mejor método del programa real, sección 15):
| Archivo | v0.4 | v0.5 | cambio | mejor fpack | v0.5 vs fpack |
|---|---|---|---|---|---|
| lights/light_02 | 6,060 | **5,920** | -2,3 % | 7,804 | -24,1 % |
| lights/light_01 | 6,052 | **5,910** | -2,3 % | 7,719 | -23,4 % |
| lights/light_03 | 6,005 | **5,863** | -2,4 % | 7,652 | -23,4 % |
| darks/dark_01 | 2,563 | **2,534** | -1,1 % | 3,478 | -27,1 % |
| darks/dark_02 | 2,880 | **2,849** | -1,1 % | 3,964 | -28,1 % |
| lights/light_04 | 6,336 | **6,184** | -2,4 % | 8,021 | -22,9 % |
| darks/dark_03 | 2,436 | **2,411** | -1,0 % | 3,328 | -27,6 % |
| darks/dark_04 | 3,597 | **3,442** | -4,3 % | 4,295 | -19,9 % |
| darks/dark_05 | 4,093 | **3,896** | -4,8 % | 4,795 | -18,8 % |
| darks/dark_06 | 4,367 | **4,153** | -4,9 % | 5,134 | -19,1 % |
| flats/flat_01 | 8,827 | **8,701** | -1,4 % | 10,489 | -17,1 % |
| flats/flat_02 | 8,724 | **8,597** | -1,5 % | 10,428 | -17,6 % |
| biases/bias_01 | 3,290 | **3,176** | -3,5 % | 3,889 | -18,3 % |
| biases/bias_02 | 2,098 | **2,079** | -0,9 % | 2,989 | -30,5 % |
| biases/bias_03 | 3,127 | **3,028** | -3,2 % | 3,858 | -21,5 % |
| biases/bias_04 | 3,247 | **3,148** | -3,1 % | 3,968 | -20,7 % |
| mono/light1.fits | 5,134 | **5,048** | -1,7 % | 6,722 | -24,9 % |
| mono/light4.fits | 4,693 | **4,587** | -2,3 % | 6,298 | -27,2 % |
| mono/flat_L.fits | 9,170 | **9,000** | -1,9 % | 9,424 | -4,5 % |
| arp316/CFA/Arp316_Session2_CFA | 6,365 | **5,927** | -6,9 % | 8,031 | -26,2 % |

16 archivos del autor: 102,1 -> 99,5 MB (-2,5 %); mejor fpack, 126,7 MB (-21,4 %).

**Hallazgo en Nikon:** el histograma tiene huecos regulares (1 de cada 4 o 5 códigos con cero apariciones), compatible con un escalado digital de la cámara o de la conversión; origen sin comprobar. `comb.py` estimó 0,29-0,50 bpp por plano. Al quitarlos, Session2 #1 pasa de 6,295 a 5,927 bpp y Session1 #1 queda un 6,6 % por debajo de la v0.4. Queda por debajo de JPEG XL e7 en planos (6,317), que no recibió este preprocesado.
Se encontró al investigar por qué Nikon empeoraba con la simplificación; no estaba en los archivos usados para afinar. No hay huecos en las cámaras del autor ni en la ASI183.

**Ajuste (4 archivos: light, dark, flat, mono light1):**
- La primera versión, con 5 contextos y tablas grandes, tardaba 3,6-4,3 s en descomprimir un light. Reducir tablas y simplificar el bucle la dejó en 1,7-1,8 s y comprimió igual o algo mejor.
- Quitar el contexto de errores W x N, el de signos, o cambiar tasas de adaptación mueve el tamaño menos de un 0,2 % en esos archivos.
- Usar f32 y ventanas densas en la predicción no aceleró de forma apreciable: el coste está en la codificación de bits.

**Verificación:** 15 tests; round trip por archivo y proceso aparte en los 20 (SHA-256); 45 archivos dañados, 45 rechazados; archivos de v0.1, v0.3 y v0.4 legibles; Sh2-240 float32, mismo tamaño que en la v0.4. La v0.4 rechaza los archivos v0.5 con un error claro.
**Tiempo** (light de 11,7 MP): 2,7-2,8 s comprimir, 1,7-1,8 s descomprimir (v0.4: 1,3-1,4 / 0,6 s). Nikon 24 MP: 5,1 / 3,5 s.
**Pendiente:** el flat mono queda en -4,5 % frente a fpack (objetivo: 5 %). Llevar la mezcla a float32. Los ejemplos `examples/*.rs` dependen de funciones internas marcadas `doc(hidden)`.

## 21. Velocidad frente a otros compresores (2026-12-31)
`speed.py`, light 12-31 (23,4 MB), 4 CPU lógicas, mejor de 3 (zstd 19, xz y JPEG XL: una sola pasada).
```
23.4 MB, 4 logical CPUs, best of 3
fpack Rice                    17.40 MB  74.4%  comp   0.18s    130 MB/s  decomp  0.19s    121 MB/s
fpack Hcompress               12.62 MB  54.0%  comp   0.48s     49 MB/s  decomp  0.58s     40 MB/s
fpack GZIP2                   12.59 MB  53.8%  comp   0.58s     40 MB/s  decomp  0.23s    101 MB/s
fitsq v0.4                     9.26 MB  39.6%  comp   1.10s     21 MB/s  decomp  0.50s     47 MB/s
fitsq v0.5                     9.04 MB  38.6%  comp   2.10s     11 MB/s  decomp  1.40s     17 MB/s
zstd 6 (1 thread)             12.21 MB  52.2%  comp   0.76s     31 MB/s  decomp  0.06s    415 MB/s
zstd 19 (1 thread)            11.19 MB  47.8%  comp  23.03s      1 MB/s  decomp  0.08s    311 MB/s
xz 6 (1 thread)               10.23 MB  43.7%  comp  24.04s      1 MB/s  decomp  0.64s     36 MB/s
JPEG XL e7 planes (4 thr)      9.94 MB  42.5%  comp   6.95s      3 MB/s  decomp  0.56s     41 MB/s
```
No es del todo homogéneo: fpack incluye disco y arranque del proceso y usa un hilo; fitsq usa 4 hilos y se cuentan sus tiempos internos; el resto trabaja en memoria. JPEG XL va sin quitar la retícula (valores múltiplos de 4).

## 22. Dos niveles: rápido y máximo (2026-12-31)
`compress` y `fitsq c` usan el nivel rápido (modo 1, el método de la v0.4); `compress_with(.., Level::Max)` y `fitsq c --max`, el máximo (modo 3, sección 20). `decompress` lee los dos. Las secciones 20 y 21 llaman "v0.5" al nivel máximo. En float32 los dos niveles producen lo mismo.
Verificado: 15 tests; 9 archivos en máximo y 9 en rápido con round trip en proceso aparte y tamaños idénticos a los de las secciones 20 y v0.4.

## 23. ¿Cuánto queda por ganar? (2026-12-31)
Consultados los libros del inicio. **Levin** (4.ª ed., código fuente en GitHub, secciones sueltas): mcd y congruencias, recurrencias lineales, diferencias finitas, probabilidad uniforme, árboles; no se encontró entropía ni Huffman en lo leído. **Shaffer** (3.2, PDF): Huffman (5.6), listas auto-organizadas con ejemplo de compresión y mención a Ziv-Lempel (9.2), árboles de decisión y cotas inferiores (7.9, cap. 15), árbol recubridor mínimo (11.5).

**Cotas** (`headroom.py`, banda central de 512 filas):
- Una predicción perfecta de la media ahorraría 0,002-0,017 bpp en las cámaras del autor y 0,06 en mono light1 (ruido blanco supuesto). En flat_L sale 0,17, pero ahí el ruido parece correlacionado y la cota no es fiable.
- Desplazamientos por columna del sensor: 0,010-0,026 bpp en lights. Por fila: 0,010-0,022 bpp en darks y biases de la SV405CC, casi iguales en los dos planos que comparten fila (r = 0,92-0,93).

**Ideas dentro de una imagen** (`examples/ideas.rs`, coste ideal, misma banda, respecto al nivel máximo):
| Idea | Lights SV | Darks/bias SV | Dark ATR | Flat SV | Mono |
|---|---|---|---|---|---|
| Segunda etapa RLS: fila, columna y otros planos | -0,27/-0,37 % | -0,27/-0,29 % | 0,00 % | -0,01 % | -0,06/-0,15 % |
| Distribuciones paramétricas en la mezcla | -0,02 % | 0,00/-0,02 % | +0,01 % | -0,01 % | -0,01/-0,02 % |
| Pesos de mezcla por energía | +0,01 % | +0,02/+0,07 % | +0,01 % | +0,01 % | 0,00/+0,02 % |
| Refinado final (APM) | -0,06/-0,08 % | -0,07/-0,09 % | +0,01 % | +0,01 % | -0,02/-0,08 % |
| Diagnóstico: modelos ya entrenados | -0,12/-0,13 % | -0,09/-0,10 % | -0,08 % | -0,05 % | -0,02/-0,04 % |

Conclusión: con estas familias de modelos, una imagen aislada da como mucho un 0,4 % más. No es una demostración de optimalidad.

**Patrón fijo entre archivos** (`crossfile.py`, `reference.py`): el residuo de cada píxel tiene una parte fija del sensor. Si dos fotos correlacionan rho, promediar n referencias da r^2 = rho^2 / (rho + (1-rho)/n). Comprobado en NGC7635 Ha: rho = 0,030, predicho r = 0,084 con n = 10, medido 0,082; con referencias de otro filtro (O3), 0,073 con n = 8, así que es el sensor y no el cielo.
Medido con archivos del autor (plano 0):
```
light_04.fits sd 19.48
  n= 1 r 0.102 saves 0.0076 bpp
  n= 2 r 0.140 saves 0.0143 bpp
  n= 3 r 0.166 saves 0.0201 bpp
dark_06.fits sd 4.23
  n= 1 r 0.290 saves 0.0635 bpp
  n= 2 r 0.325 saves 0.0807 bpp
```
Extrapolado con la fórmula, 20 referencias: lights SV ~0,9 %, dark SV 300 s ~5 %, dark ATR 180 s ~3 %, ASI183 ~0,2 %. **Sin comprobar con 20 archivos reales del autor** y sin contar el coste de guardar la referencia. Inconveniente: el archivo solo se puede abrir si se conserva la referencia. Esto matiza el descarte de la sección 4 (reutilizar entre fotogramas): con una sola pareja no compensa; con el promedio de muchas, en darks podría.

**Decisión (2026-12-31):** descartado el patrón de referencia. El compresor debe ser genérico, para FITS de cualquier cámara, y cada archivo debe poder abrirse por sí solo.

## 24. Muestra pública variada (2026-12-31)
43 archivos FITS (651 MB en `data/public/`, fuera de git), uno a tres por instrumento. `scripts/download_public.py` los vuelve a bajar.
Fuentes: AstroCompress en Hugging Face (Keck LRIS, HST ACS, JWST NIRCam, SDSS, INT, JKT, LCO, TJO, WHT), Zenodo (Stellina IMX178: 6976944 y 6874896, licencia no comercial; Steward, CTIO, Ckoirama, DDOTI y ASI432MM: 8102655; ALFOSC: 7744446; PANOPTES Canon: 24466636; Canon 6D: 24330573; AspenCG16: 3245296; SIMON: 25461038), astropy-data, photutils-datasets y muestras de la NASA.
`bench_public.py`: mejor de los modos sin pérdida de fpack real contra fitsq v0.5, round trip verificado en todos. Tabla completa en `results/public_v05.txt`.

| Grupo | Archivos | fpack | fitsq rápido | fitsq máximo | fitsq pierde en |
|---|---|---|---|---|---|
| Tipos cubiertos (16 bits 2D y float32 en la HDU primaria) | 22 | 148,3 MB | 133,7 (-9,9 %) | 127,8 (-13,8 %) | 1 |
| Tipos sin cubrir (van por zlib) | 19 | 113,6 MB | 131,8 (+16,1 %) | igual | 15 |

Quedan fuera de la tabla `alfosc_bias` y `alfosc_flat`: fpack los rechaza porque les falta el relleno final a 2880 bytes; fitsq los comprime (22 % y 40 % del original).

- **Tipos sin cubrir que aparecen:** 16 bits con NAXIS=3 o 4 (a menudo un eje de tamaño 1), imágenes en extensiones (HST, JWST, EUVE, NICMOS), enteros de 32 bits, float64.
- **Códigos nunca usados:** no son una rareza de la Nikon. Stellina (IMX178) usa 620 de 1247 códigos y PANOPTES (Canon) 713 de 2849 entre los percentiles 1 y 99. En Stellina el nivel máximo gana un 28-29 % a fpack y el rápido, que no elimina huecos, solo un 5 %. Conviene llevarlo al nivel rápido.
- **Única derrota en tipos cubiertos:** `dss_float.fits`, placa fotográfica digitalizada del DSS (+11 % rápido, +9 % máximo). Gana GZIP. El DSS se distribuyó con compresión con pérdida, lo que podría dejar repeticiones; hipótesis sin comprobar.
- **Más realista que las cifras anteriores:** en cámaras ajenas la ventaja típica del nivel rápido va del 5 al 26 %, no del 21 al 23 % de los lights del autor.

## 25. `fitsq` v0.6: cualquier tipo de imagen FITS (2026-12-31)
**Diseño** (`fitsq/src/hdu.rs`, modo 4 dentro de `FSQ3`; sustituye a los modos 1-3 al comprimir, que se siguen leyendo):
1. Recorre todas las HDU. Cada imagen es un bloque; las tablas binarias se transponen por filas y van con zlib; cabeceras, relleno y lo que no se entienda comparten un flujo zlib.
2. Conversión sin pérdida de cualquier tipo a u16 o f32: BITPIX 8 y 16 directos; 32 con base, desplazamiento y excepciones, o como f32 si cabe; float32/64 con valores múltiplos de 2^-e (e <= 8) en rango de 16 bits, como enteros; float64 exacto en f32, como f32; el resto, f32 truncado + 29 bits bajos con zlib.
3. Cualquier NAXIS. Ejes de tamaño 1 ignorados, color intercalado separado, planos diminutos apilados.
4. Mosaico Bayer detectado por los datos (vecinos a distancia 2 más parecidos que a distancia 1); la palabra clave solo ayuda.
5. En cubos de enteros se prueba en una franja central el códec float, que predice un plano con los anteriores.
6. Nivel rápido: ahora elimina también los códigos nunca usados y codifica franjas de ~1024 filas en paralelo.
7. Si zlib con bytes separados gana en una muestra central, se usa zlib en ese bloque.

**Muestra pública** (`results/public_v06.txt`, 41 archivos comparables con fpack real, mejor de sus modos sin pérdida):
| | fpack | rápido | máximo |
|---|---|---|---|
| Total | 261,9 MB | 223,2 (-14,8 %) | 218,8 (-16,5 %) |
| Mediana por archivo | | -13,3 % | -15,4 % |
| Peor / mejor archivo | | -3,9 / -41,2 % | -3,9 / -46,7 % |
| Archivos en los que pierde (v0.5: 16) | | 0 | 0 |

Casos destacados: JWST NIRCam, de +10 a -41 % (predicción entre lecturas sucesivas); `dss_float`, de +11 a -4,5 % (lo resuelve zlib por bytes); Stellina rápido, de -5 a -27 %.
**Sesgo:** el diseño se decidió viendo estos mismos archivos. Haría falta otra muestra nueva para una cifra imparcial.

**Verificación:** 19 tests; round trip por archivo en los 43 públicos (ambos niveles) y en los 26 anteriores (22 del autor); 45 copias dañadas de un archivo con extensiones, 45 rechazadas; archivos de v0.1, v0.3, v0.4 y v0.5 (modos 1, 2 y 3) legibles. Archivos del autor: tamaños iguales salvo unos bytes; Nikon rápido, -6,0 %.
**Tiempo** (rápido): light 11,7 MP 1,5-1,7 / 0,9-1,1 s (v0.5: 1,6 / 0,7); TJO 4096x4096, 1,6 / 1,0 s (v0.5, por zlib: 18,2 / 0,2).
**Sin cubrir o mejorable:** el nivel máximo no mejora los float32; las tablas solo usan zlib; los archivos ya comprimidos con fpack (.fz) no se recomprimen; los grupos aleatorios van por zlib.

## 26. v0.6 en una muestra nueva, sin tocar el código (2026-12-31)
38 archivos (1,1 GB en `data/holdout/`) de instrumentos no usados en el diseño, salvo la ASI183MM de `wasp74` (cámara ya vista, otro observador). Lista fijada antes de medir; `scripts/download_holdout.py` elige por regla los archivos de cada paquete. Origen: Zenodo (registros en el script). TOFES no se pudo leer y HMI no tenía archivos del tamaño fijado. Binario idéntico al del commit dfd93ef. Tabla en `results/holdout_v06.txt`.

**Round trip:** 38 de 38 exactos en los dos niveles.

| Grupo | Archivos | fpack | rápido | máximo | mediana rápido | pierde |
|---|---|---|---|---|---|---|
| Enteros de 8 y 16 bits (casi todo cámaras) | 11 | 79,6 MB | -10,1 % | -11,7 % | -13,6 % | 0 |
| Coma flotante (casi todo procesado) | 18 | 233,2 MB | **+2,3 %** | +2,3 % | -2,6 % | 5 |
| Todos | 29 | 312,8 MB | -0,8 % | -1,3 % | -6,4 % | 5 |

Fuera de la tabla: `chiron` (solo tablas, que fpack no comprime) y 8 archivos donde fpack no dio una copia bit a bit con ningún modo. En los que se miraron cambia el patrón de bits de los NaN (vlt_sphere, longmarch, hst_ngc3862_1) o convierte -0,0 en 0,0 (niris): los valores son equivalentes, no idénticos. `gmn_meteor_8bit` no se pudo desempaquetar (estado 221) y en `moa_1` falló con error de memoria.

**La cifra de la sección 25 (-14,8 %, 0 derrotas) no se sostiene en datos nuevos:** con enteros la ventaja se confirma; con coma flotante procesada, no.

**Causas de las 5 derrotas:**
- `vla_m81` (+84 %) y `gmos_0` (+36 %): zonas vacías grandes (91 % NaN, 67 % ceros). La lista de NaN gasta bytes por píxel y el borde de los ceros estropea predicción y contextos. zlib resume esas zonas casi gratis.
- `moa_0` (+48 %): la segunda imagen es float64 con pocos valores distintos (2216 en una muestra de 1 de cada 20): una tabla de valores e índices la resolvería.
- `dawn_ceres` (+1 %): mapas procesados, 11 % de ceros. Sin causa confirmada.
- La prueba con zlib solo mira el centro de la imagen, que no es representativo en estos casos.

**Propuesta v0.7:** máscara aparte para NaN y valores constantes; tabla de valores si hay pocos distintos; muestra de zlib repartida por la imagen; enteros de 64 bits. Tras diseñarla con esta muestra, hará falta una tercera para validarla.

## 27. `fitsq` v0.7: zonas vacías, tabla de valores y enteros de 64 bits (2026-12-31)
Responde a las 5 derrotas de la sección 26. El contenedor sigue en modo 4, con tres bloques nuevos (la v0.6 no los lee; la v0.7 lee todo lo anterior).

**Cambios**
- `MASKED`: detecta hasta 3 patrones de bits repetidos (NaN, -0,0, infinitos, ceros u otra constante) en una muestra de unos 65 000 píxeles. Un patrón que no es un número normal entra desde el 1 % de los píxeles; un valor normal, desde el 0,1 %. El mapa de posiciones se codifica con un modelo binario adaptativo de 6 vecinos y el códec float se salta esos píxeles: ni se codifican ni entran en el ajuste del predictor.
- `PALETTE`: si hay como mucho 65 536 valores distintos (y no más de n/16), tabla ordenada más índices tratados como enteros. Si también se puede usar el códec float, se queda el menor.
- `I64`: enteros de 64 bits cuyo rango cabe en 32.
- Comparación con zlib en 16 trozos de hasta 65 536 valores repartidos por la imagen, en vez de solo el centro.

**Errores encontrados al medir**
- El muestreo de patrones leía fuera de la imagen cuando el tamaño no era múltiplo del paso: cierre con error en 3 archivos (alma_gmaur, cfht_y, longmarch). Los tests no lo cubrían; añadido uno.
- La primera versión de la comparación con zlib usaba 8 trozos con dos en los extremos, a menudo vacíos: zlib parecía mejor y se comprimía toda la imagen en balde (NGC 1893, 18 s a 42 s; gmos_0, 2,2 s a 10,4 s). Intento fallido: 32 trozos de 8192 valores, demasiado cortos para zlib (dss_float +16 %, meteor_nl +8 %). Solución: 16 trozos centrados de 65 536.

**Tercera muestra** (`scripts/download_holdout2.py`, 35 archivos, lista fijada antes de medir): 7 cámaras de LCO, SDO/AIA, Hinode, ALMA, e-MERLIN, Herschel, MUSE, STIS, IRDIS, Dawn, Pan-STARRS, fotos desde la ISS, auroras, simulaciones y tres casos no astronómicos (tomografía óptica y de neutrones, fluorescencia). No se obtuvieron SDSS (sin conexión) ni varios paquetes sin FITS del tamaño fijado. `ps1_stack` y los AIA venían ya comprimidos; se descomprimieron antes. `ps1_stack` lleva además pérdida por cuantización en origen.

Cifra imparcial, con el código congelado antes de medir (`holdout2_v07_frozen.*`): rápido **-14,5 %**, máximo **-16,3 %**, mediana -14,4 % en ambos, 1 derrota de 31 (`root_oct_0`, +2,4 % / +0,1 %).

El arreglo de velocidad es posterior y cambia el tamaño de ese archivo (-6 %), con lo que desaparece la derrota. No se buscaba, pero la cifra final de esta muestra ya no es estrictamente imparcial:

| Muestra (versión final) | Comparables | fpack | rápido | máximo | mediana (r/m) | peor (r/m) | derrotas |
|---|---|---|---|---|---|---|---|
| 1: vista al diseñar v0.6 | 41 | 261,9 MB | -14,8 % | -16,5 % | -13,3 / -15,4 % | -3,9 / -3,9 % | 0 |
| 2: vista al diseñar v0.7 (sin `chiron`) | 29 | 312,8 MB | -16,6 % | -17,2 % | -9,4 / -9,4 % | -1,3 / -1,3 % | 0 |
| 3: nueva | 31 | 219,3 MB | -14,8 % | -16,5 % | -14,4 / -14,4 % | -1,7 / -1,7 % | 0 |

En la muestra 3, enteros (16): -12,6 / -14,9 %; coma flotante (15): -20,3 / -20,8 %. Casos de la sección 26: vla_m81 de +84 % a -27 %, gmos_0 de +36 % a -2 %, moa_0 de +48 % a -64 %, dawn_ceres de +1 % a -9 %.

**Comprobaciones:** round trip exacto en los 116 archivos y los dos niveles; 22 tests; 135 copias dañadas, 0 aceptadas; 32 de 32 archivos escritos con v0.1, v0.3, v0.4, v0.5 y v0.6 se leen bien (hecho antes del arreglo de velocidad, que solo toca el compresor).

**Archivos del autor (26):** round trip exacto en los dos niveles con la versión final; mismo tamaño salvo dos apilados con zonas vacías: Flaming Star -1,3 % y NGC 1893 -1,8 %.

**Tiempos** (nivel rápido, compresión con verificación incluida, v0.6 frente a v0.7 final): NGC 1893 (345 MB) 18,1 y 20,1 s; gmos_0 2,2 y 2,0 s. Light de 11,7 MP, series alternadas, mejor de 4: v0.6 1,9 y 2,4 s; v0.7 2,3 y 2,4 s. La variación entre series es tan grande como la diferencia entre versiones.

**Límites:** el nivel máximo sigue sin aportar casi nada en coma flotante. Con 31 archivos, la cifra general depende de la selección. En coma flotante con ruido puro la ventaja es pequeña (cfht_y -1,3 %, alma_logo -1,7 %).

## 28. fitszip 1.0 y corrección de la comparación con fpack (2027-01-01)
**Error de medición.** `bench_public.py` pasaba `-q 0` a todos los modos de fpack. Con Rice y Hcompress, fpack responde "`-q 0' only allowed with GZIP" y termina, y el script lo contaba como "modo sin copia exacta" sin avisar. En las tres muestras públicas, por tanto, el rival era solo GZIP. Se descubrió al escribir `noise_floor.py`, que sí comprueba los errores. No afecta a la sección 15 (`bench_fpack.py` no usaba `-q 0` en enteros).
Corrección: opciones separadas por tipo, se guarda el motivo de cada fallo (`fpack_failed`) y se añaden Rice y Hcompress con la imagen entera (`-w`). `fix_fpack.py` volvió a medir fpack en los 116 archivos y actualizó los JSON y TXT de v0.5 a v0.7. Hcompress con la imagen entera es el mejor modo en 38 de los 62 archivos de enteros, y Rice con la imagen entera en 9.

| Muestra | Comparables | Mejor fpack | rápido | máximo | mediana (r/m) | derrotas (r/m) | cifra anterior, errónea |
|---|---|---|---|---|---|---|---|
| 1 | 41 | 249,3 MB | -10,5 % | -12,2 % | -7,2 / -8,8 % | 0 / 0 | -14,8 / -16,5 % |
| 2 | 29 | 312,3 MB | -16,5 % | -17,1 % | -9,2 / -9,4 % | 0 / 0 | -16,6 / -17,2 % |
| 3, código congelado | 31 | 208,8 MB | **-10,2 %** | **-12,2 %** | -10,1 / -11,1 % | 1 / 1 | -14,5 / -16,3 % |
| 3, versión final | 31 | 208,8 MB | -10,5 % | -12,3 % | -10,1 / -11,1 % | 0 / 0 | -14,8 / -16,5 % |
| Las tres | 101 | 770,4 MB | -12,9 % | -14,2 % | -8,1 / -9,4 % | 0 / 0 | |

Enteros (62): -9,2 % en rápido (antes -13,7 %); coma flotante (39): -18,3 %, sin cambio. Con las versiones antiguas: v0.5 perdía en 18 archivos de la muestra 1 (+6,5 % en total, por los tipos que no cubría) y v0.6 quedaba en -1,5 % en la muestra 2.
Archivos del autor de 16 bits, con todos los modos (`user_fpack.py`): -19,4 % y -21,4 %, como en la sección 15; solo cambia `bias_01` (Hcompress con imagen entera).

**Versión 1.0.** Mismo formato y mismos bytes que la v0.7: 232 de 232 compresiones idénticas (116 archivos, dos niveles). Decodificador reescrito para comprobar cada dato que lee, sin `unsafe` ni `catch_unwind`; prueba con 1500 mutaciones de cada uno de 18 cuerpos, sin CRC que las pare y con comprobación de desbordamiento activada. 70 archivos sintéticos escritos con v0.1, v0.3 a v0.7 y v1.0, todos legibles. `docs/FORMAT.md` describe el formato; `docs/reference_decoder.py`, escrito a partir de esa descripción por el mismo autor, lee los 70. La primera vez fallaron 16: la descripción decía 56 vecinos en el nivel máximo y son 44.

**Distancia al límite** (`noise_floor.py`; imágenes sintéticas de 2048x2048 con cielo suave y ruido blanco, entropía conocida; bits por píxel y exceso):
```
image                    ideal           fast            max         best fpack     JPEG XL e7   bits per pixel, excess over the ideal
Gaussian, sigma 2        3.061   3.178  +3.8%   3.091  +1.0% hcompw  3.653 +19.3%   3.310  +8.1%
Gaussian, sigma 10       5.370   5.510  +2.6%   5.404  +0.6% hcompw  5.768  +7.4%   5.860  +9.1%
Gaussian, sigma 50       7.687   7.856  +2.2%   7.726  +0.5% hcompw  8.058  +4.8%   8.248  +7.3%
Poisson                  7.206   7.364  +2.2%   7.241  +0.5% hcompw  7.570  +5.1%   7.757  +7.7%
```

## 29. Otros compresores, qué aporta cada pieza y tiempos (2027-01-01)
**Qué aporta cada pieza** (`ablation.py`, `results/ablation.json`): copias del compresor con una idea desactivada, nivel rápido, 102 archivos públicos, round trip comprobado en todos.
```
full                           +0.00 %  files changed by more than 0.1 %: 0, failed 0
no lattice                     +0.47 %  files changed by more than 0.1 %: 4, failed 0
lattice without exceptions     +0.00 %  files changed by more than 0.1 %: 0, failed 0
no holes                       +0.53 %  files changed by more than 0.1 %: 3, failed 0
no lattice, no holes           +1.16 %  files changed by more than 0.1 %: 7, failed 0
no mosaic split                +0.37 %  files changed by more than 0.1 %: 3, failed 0
no mask                        +0.16 %  files changed by more than 0.1 %: 9, failed 0
no palette                     +5.74 %  files changed by more than 0.1 %: 2, failed 0
no scaled integers             -0.02 %  files changed by more than 0.1 %: 4, failed 0
no integer conversions         +5.79 %  files changed by more than 0.1 %: 6, failed 0
no cross-plane prediction      +1.05 %  files changed by more than 0.1 %: 5, failed 0
least squares instead of L1    +0.97 %  files changed by more than 0.1 %: 75, failed 0
fixed predictor (W+N)/2        +5.63 %  files changed by more than 0.1 %: 89, failed 0
no zlib alternative            +0.53 %  files changed by more than 0.1 %: 8, failed 0
```
- Las correcciones de valores afectan a pocos archivos pero mucho: sin retícula, `wasp74` +19 % y `bw3_tar` +15 %; sin huecos, Stellina +30 %; sin tabla de valores, `moa_0` +311 %; sin máscara, `wsrt_halogas` +33 %; sin predicción entre planos, JWST +54 %.
- La tolerancia a excepciones de la retícula no cambia nada en las muestras públicas; solo sirve en los archivos del autor.
- Mejorable: `allsky_dk` ocuparía un 37 % menos con la tabla de valores que con la conversión a enteros.

**Otros compresores** (`others.py`, `results/others.json`; planos de bytes separados salvo en bzip2; JPEG-LS y JPEG XL solo con 8 y 16 bits, sin preprocesado; round trip comprobado): fitszip gana en total a los seis, pero no en todos los archivos. Frente al mejor de los seis en cada archivo: rápido -2,8 % y mayor en 41 de 101; máximo -4,2 % y mayor en 19. Peores casos: `dss_float` (+97 % frente a pcodec), `dss_horsehead` (+74 %), `allsky_dk` (+54 % frente a bzip2), `gmos_1` (+21 % frente a xz), `meteor_nl` (+20 % frente a bzip2), `alma_mom1` (+18 %).
En el DSS, los píxeles cercanos difieren en múltiplos de un paso local (60, 35...), probable huella de su compresión con pérdida; hipótesis sin comprobar. **Propuesta v1.1:** sustituir zlib por un método más fuerte en el plan alternativo, y probar la tabla de valores también en enteros.

**Tiempos** (`speed.py`, mono light1, 20,2 MP, ordenador sin otra carga):
```
40.4 MB, 4 logical CPUs, best of 3
fpack Rice                    24.60 MB  60.9%  comp   0.37s    110 MB/s  decomp  0.54s     75 MB/s
fpack Hcompress               16.96 MB  42.0%  comp   1.04s     39 MB/s  decomp  1.35s     30 MB/s
fpack Hcompress whole         16.74 MB  41.5%  comp   1.75s     23 MB/s  decomp  1.65s     25 MB/s
fpack GZIP2 whole             17.01 MB  42.1%  comp   1.09s     37 MB/s  decomp  0.72s     56 MB/s
fitszip                       12.96 MB  32.1%  comp   2.60s     16 MB/s  decomp  1.70s     24 MB/s
fitszip --max                 12.73 MB  31.5%  comp   3.30s     12 MB/s  decomp  2.80s     14 MB/s
zstd 6 (1 thread)             16.44 MB  40.7%  comp   1.47s     27 MB/s  decomp  0.10s    404 MB/s
zstd 19 (1 thread)            14.76 MB  36.6%  comp  61.92s      1 MB/s  decomp  0.12s    338 MB/s
xz 6 (1 thread)               14.06 MB  34.8%  comp  65.09s      1 MB/s  decomp  0.82s     49 MB/s
bzip2 9 (1 thread)            13.83 MB  34.3%  comp   4.12s     10 MB/s  decomp  1.84s     22 MB/s
JPEG XL e7 (4 thr)            13.77 MB  34.1%  comp   5.13s      8 MB/s  decomp  0.70s     58 MB/s
```

## 30. Ahorro frente al FITS sin comprimir (2027-01-01)
Mismos resultados de los 101 archivos públicos, comparados con el tamaño original (`paper/make_tables.py`): 1771,4 MB → 670,9 MB. fitszip ahorra el 62,1 % (rápido) y el 62,7 % (máximo); el mejor modo de fpack, el 56,5 %. Por archivo: mediana 63,7 %, de 15,0 a 99,7 %, mitad central entre 47 y 74 %. Muestra 3 con código congelado: 54,8 y 55,8 %.

**Apilados y editados del autor con la 1.2.0** (`user_savings.py`, `results/user_float_v12.json`, float32, round trip comprobado con SHA-256): apilados 37,8, 35,8, 40,4 y 35,3 %; editados 44,4 y 46,4 %. Mejor modo sin pérdida de fpack: de 31,0 a 36,2 %. El nivel máximo no cambia nada en float32.

**Ejemplo de una noche** (cámara de 11,7 MP, media de 11 tomas medidas por un número supuesto de tomas: 100 lights, 30 darks, 30 flats, 50 bias): 4,91 GB → 1,69 GB (-65,7 %); fpack, 2,09 GB. Archivos no públicos.

## 31. Revisión del paper (2027-01-02)
- **Corrección de la sección 25 (Canon):** los 713 códigos de 2849 de PANOPTES son los usados, todos múltiplos de 4: es un factor común, no huecos. El paper lo presentaba como ejemplo de códigos que faltan. En la Nikon D7200 faltan entre el 20 y el 30 % de los códigos de cada color (dos fotos, códigos con vecinos frecuentes); en la Stellina, la mitad del total.
- **PLIO** (`fpack_plio.py`, `results/fpack_plio.json`): el único modo de fpack sin medir. Copia exacta en 54 de los 62 archivos de enteros; nunca es el mejor (como poco, un 37 % más que el mejor de los otros). Las cifras no cambian.
- **Fuera de la comparación:** 15 de 116 archivos: 13 sin copia exacta con ningún modo de fpack, `chiron` (solo tablas) y `fluorescence` (no es un FITS válido). La ablación usa 102 porque incluye `chiron`.
- Bibliografía comprobada en Crossref y arXiv: corregidas las páginas de Pence 2010 (1065-1076) y el año de la convención de mosaicos (2012), y completados tres registros.

## 32. ¿Merece la pena admitir XISF? (2027-01-02)
Estudio previo, sin cambios en fitszip (`xisf_bench.py`; la procedencia de los archivos está en el script). Píxeles de cinco archivos XISF públicos, pasados a FITS con las mismas muestras, frente a los códecs de XISF tras separar los bytes (lz4hc 9, zlib 6, zstd 3; zstd 19 solo en imágenes de menos de 30 MB). Round trip comprobado en todos. Ahorro frente a los píxeles sin comprimir:

| Imagen | Tipo | MB | lz4hc | zlib | zstd 3 | zstd 19 | fitszip | máximo | rápido frente al mejor códec |
|---|---|---|---|---|---|---|---|---|---|
| nina (toma, N.I.N.A.) | u16 | 93,6 | 49,4 % | 64,0 % | 63,7 % | | 70,6 % | 71,1 % | -18,4 % |
| rustafits (toma, N.I.N.A.) | u16 | 51,9 | 44,5 % | 53,5 % | 52,5 % | | 62,4 % | 63,2 % | -19,1 % |
| master_corrected (apilado, PixInsight) | f32 | 24,9 | 23,7 % | 30,2 % | 29,5 % | 30,7 % | 34,0 % | 34,0 % | -4,9 % |
| master_drizzle (apilado, PixInsight) | f32 | 10,7 | 30,8 % | 35,1 % | 34,6 % | 35,7 % | 37,8 % | 37,8 % | -3,1 % |
| color1024 (casi vacía) | u16 | 6,3 | 99,5 % | 99,7 % | 99,9 % | 99,9 % | 99,7 % | 99,8 % | pierde: 3,7 veces mayor |

**Archivos intermedios, simulados** (no se encontraron reales; recortes, f32): calibrada mono -0,7 %; calibrada y alineada con Lanczos-3 -1,6 %; con flat artificial e interpolación bilineal del color -8,1 %; lo mismo y alineada -8,9 %. Sin aplicar el flat sale -41,3 %, pero no es realista: quedan pocos valores distintos.

- Tiempos (rustafits, otra prueba a la vez, orientativos): fitszip 4,0 a 4,9 s / 1,6 s; zlib 1,9 a 2,4 / 0,2 s; zstd 3 0,1 a 0,2 / 0,1 s.
- La cabecera de los apilados de PixInsight es XML de 1,3 MB (5 a 6 % del archivo) y deflate la deja en 0,1 MB.
- 4 de los 5 archivos venían sin comprimir; rustafits, con lz4hc+sh.
- **Dificultades:** devolver byte a byte un XISF ya comprimido exige repetir su compresión exacta, con la misma biblioteca y nivel; el formato 1.0 necesitaría un tipo de contenido nuevo, que las versiones actuales no abrirían. PixInsight abre sus XISF comprimidos sin pasos previos; un `.fzip` solo compensa para archivar.

**Decisión:** pendiente para después de publicar el paper. Alcance propuesto: XISF sin comprimir; los ya comprimidos, tal cual. Antes hay que medir más archivos reales, sobre todo intermedios.
