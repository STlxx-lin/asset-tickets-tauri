#Requires -Version 5.1
<#
.SYNOPSIS
  把密钥写入 Windows 凭据管理器，替代 .env 里的明文。
.DESCRIPTION
  应用取值顺序：环境变量 > 凭据管理器 > .env。
  写入凭据管理器后，.env 里的对应项可删除。
.EXAMPLE
  .\secrets.ps1 set ADMIN_PASSWORD
  .\secrets.ps1 set DB2_PASSWORD
  .\secrets.ps1 get ADMIN_PASSWORD
  .\secrets.ps1 remove API_TOKEN
#>
param(
  [Parameter(Mandatory)][ValidateSet("set","get","remove")]
  [string]$Action,
  [Parameter(Mandatory)][string]$Key
)

$target = "wms/$Key"

switch ($Action) {
  "set" {
    $secure = Read-Host "请输入 $Key" -AsSecureString
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    $value = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
    [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
    cmdkey /generic:$target /user:wms /pass:$value | Out-Null
    if ($LASTEXITCODE -eq 0) { Write-Host "已写入凭据管理器: $target" -ForegroundColor Green }
    else { throw "cmdkey 写入失败 ($LASTEXITCODE)" }
  }
  "get" {
    # cmdkey 不支持读回；这里只确认存在性
    $out = cmdkey /list:$target 2>&1
    if ($out -match [regex]::Escape($target)) { Write-Host "凭据存在: $target" -ForegroundColor Green }
    else { Write-Host "未找到: $target" -ForegroundColor Yellow }
  }
  "remove" {
    cmdkey /delete:$target
  }
}
