# Descarga los datos públicos de prueba a ..\data (PowerShell, requiere git). ~4 GB en total.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..\data")
if (-not (Test-Path ngc7635)) { git clone --depth 1 https://github.com/mlnoga/dataset-NGC7635-nb ngc7635 }
if (-not (Test-Path arp316)) { git clone --depth 1 https://github.com/mlnoga/dataset-arp316-RGB-bayer arp316 }
if (-not (Test-Path photutils-datasets)) { git clone --depth 1 https://github.com/astropy/photutils-datasets }
New-Item -ItemType Directory -Force mono | Out-Null
Copy-Item "ngc7635\Ha\2020-05-15_23-22-45_Bubble Nebula_Ha_G150.00_O18.00_-20.00_600.00s_1.fits" mono\light1.fits
Copy-Item "ngc7635\Ha\2020-05-15_23-53-36_Bubble Nebula_Ha_G150.00_O18.00_-20.00_600.00s_1.fits" mono\light2.fits
Copy-Item "ngc7635\O3\2020-05-18_00-33-59_Bubble Nebula_O3_G150.00_O18.00_-20.00_400.00s_3.fits" mono\light3.fits
Copy-Item "ngc7635\S2\2020-05-18_01-41-46_Bubble Nebula_S2_G150.00_O18.00_-20.00_500.00s_5.fits" mono\light4.fits
Copy-Item ngc7635\calib\flat_L.fits mono\flat_L.fits
Copy-Item ngc7635\calib\dark_L.fits mono\dark_L.fits
Write-Host "Listo. Nikon Bayer: data\arp316\CFA\*.fit.gz"
