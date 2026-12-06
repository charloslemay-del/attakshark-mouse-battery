@echo off
echo Building MouseBatteryMonitor.exe...
python -m PyInstaller --noconfirm --onefile --windowed --name MouseBatteryMonitor --distpath "%~dp0." "%~dp0mouse_battery.py"
echo Done!
pause
