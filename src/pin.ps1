$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName PresentationFramework
$stream = New-Object IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($stream)
$stream.Position = 0
$bitmap = New-Object Windows.Media.Imaging.BitmapImage
$bitmap.BeginInit()
$bitmap.StreamSource = $stream
$bitmap.EndInit()
$image = New-Object Windows.Controls.Image
$image.Source = $bitmap
$window = New-Object Windows.Window
$window.Title = $env:PIN_TITLE
$window.Opacity = [int]$env:PIN_OPACITY / 100
$window.WindowStyle = 'None'
$window.SizeToContent = 'WidthAndHeight'
$window.Topmost = $true
$window.Content = $image
$window.Add_MouseLeftButtonDown({ $window.DragMove() })
$window.Add_MouseRightButtonDown({ $window.Close() })
$window.Add_KeyDown({ if ($_.Key -eq 'Escape') { $window.Close() } })
$window.Add_MouseWheel({
    $factor = if ($_.Delta -gt 0) { 1.2 } else { 1/1.2 }
    $image.Width = [Math]::Min(8192.0, [Math]::Max(1.0, $image.ActualWidth * $factor))
})
$window.ShowDialog() | Out-Null
