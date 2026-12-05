var
  InstallerRussian: Boolean;
  RussianButton, EnglishButton, LicenseButton, InstallInfoButton: TNewButton;
  DirectionTitle, DirectionHint, FolderTitle, InstallPercent: TNewStaticText;
  DesktopShortcut, AcceptLicense: TNewCheckBox;

function InstallerText(const Russian, English: String): String;
begin
  if InstallerRussian then
    Result := Russian
  else
    Result := English;
end;

function SetupLabel(Parent: TWinControl; FontSize: Integer; Bold: Boolean): TNewStaticText;
begin
  Result := TNewStaticText.Create(WizardForm);
  Result.Parent := Parent;
  Result.AutoSize := False;
  Result.Font.Size := FontSize;
  if Bold then
    Result.Font.Style := [fsBold];
end;

procedure UpdateInstallButton;
begin
  if WizardForm.CurPageID = wpSelectDir then
    WizardForm.NextButton.Enabled := AcceptLicense.Checked and (Trim(WizardForm.DirEdit.Text) <> '');
end;

procedure SetupFieldChanged(Sender: TObject);
begin
  UpdateInstallButton;
end;

procedure ApplyInstallerText;
begin
  WizardForm.Caption := InstallerText('PlaySpace — установщик', 'PlaySpace — Setup');
  WizardForm.PageNameLabel.Caption := 'PlaySpace';
  WizardForm.PageDescriptionLabel.Caption := InstallerText('Установщик для Windows', 'Windows installer') + '  ·  {#AppVersion}';
  DirectionTitle.Caption := InstallerText('Установка PlaySpace', 'Install PlaySpace');
  DirectionHint.Caption := InstallerText(
    'Приложение установится для текущего пользователя. Библиотека и настройки сохранятся.',
    'PlaySpace is installed for your Windows account. Your library and settings are kept.');
  FolderTitle.Caption := InstallerText('Папка установки', 'Installation folder');
  WizardForm.DirBrowseButton.Caption := InstallerText('Обзор…', 'Browse…');
  DesktopShortcut.Caption := InstallerText('Создать ярлык на рабочем столе', 'Create a desktop shortcut');
  AcceptLicense.Caption := InstallerText('Принимаю условия лицензии MIT', 'I accept the MIT license');
  LicenseButton.Caption := InstallerText('Лицензия MIT', 'MIT license');
  InstallInfoButton.Caption := InstallerText('Об установке', 'About setup');
  WizardForm.CancelButton.Caption := InstallerText('Отмена', 'Cancel');
  RussianButton.Enabled := not InstallerRussian;
  EnglishButton.Enabled := InstallerRussian;
  case WizardForm.CurPageID of
    wpSelectDir:
      begin
        WizardForm.NextButton.Caption := InstallerText('Установить', 'Install');
        UpdateInstallButton;
      end;
    wpInstalling:
      WizardForm.StatusLabel.Caption := InstallerText('Копирование файлов PlaySpace…', 'Copying PlaySpace files…');
    wpFinished:
      begin
        WizardForm.NextButton.Caption := InstallerText('Готово', 'Finish');
        WizardForm.FinishedHeadingLabel.Caption := InstallerText('PlaySpace готов к запуску', 'PlaySpace is ready');
        WizardForm.FinishedLabel.Caption := InstallerText(
          'Откройте PlaySpace из меню «Пуск».', 'Open PlaySpace from the Start menu.');
      end;
  end;
end;

procedure ChooseInstallerLanguage(Sender: TObject);
begin
  InstallerRussian := Sender = RussianButton;
  ApplyInstallerText;
end;

procedure ViewInstallerDocument(Sender: TObject);
var
  Dialog: TSetupForm;
  Text: TNewMemo;
  Dismiss: TNewButton;
  Content: String;
  EnglishStart: Integer;
begin
  Dialog := CreateCustomForm(ScaleX(520), ScaleY(380), True, True);
  try
    if Sender = LicenseButton then
    begin
      Dialog.Caption := LicenseButton.Caption;
      Content := WizardForm.LicenseMemo.Text;
      EnglishStart := Pos('MIT License', Content);
      if not InstallerRussian and (EnglishStart > 0) then
        Content := Copy(Content, EnglishStart, Length(Content));
    end
    else
    begin
      Dialog.Caption := InstallInfoButton.Caption;
      Content := WizardForm.InfoBeforeMemo.Text;
    end;
    Dialog.Position := poOwnerFormCenter;
    Text := TNewMemo.Create(Dialog);
    Text.Parent := Dialog;
    Text.ReadOnly := True;
    Text.ScrollBars := ssVertical;
    Text.SetBounds(ScaleX(16), ScaleY(16), Dialog.ClientWidth - ScaleX(32), Dialog.ClientHeight - ScaleY(72));
    Text.Text := Content;
    Dismiss := TNewButton.Create(Dialog);
    Dismiss.Parent := Dialog;
    Dismiss.Caption := InstallerText('Закрыть', 'Close');
    Dismiss.Default := True;
    Dismiss.Cancel := True;
    Dismiss.ModalResult := mrOk;
    Dismiss.SetBounds(Dialog.ClientWidth - ScaleX(116), Dialog.ClientHeight - ScaleY(42), ScaleX(100), ScaleY(26));
    Dialog.ShowModal;
  finally
    Dialog.Free;
  end;
end;

procedure LayoutDirectionPage;
var
  Width: Integer;
begin
  Width := WizardForm.SelectDirPage.ClientWidth;
  DirectionTitle.SetBounds(0, ScaleY(5), Width, ScaleY(42));
  DirectionHint.SetBounds(0, ScaleY(52), Width - ScaleX(14), ScaleY(36));
  FolderTitle.SetBounds(0, ScaleY(105), Width, ScaleY(18));
  WizardForm.DirEdit.SetBounds(0, ScaleY(126), Width - ScaleX(117), ScaleY(26));
  WizardForm.DirBrowseButton.SetBounds(Width - ScaleX(106), ScaleY(125), ScaleX(106), ScaleY(28));
  DesktopShortcut.SetBounds(0, ScaleY(175), Width, ScaleY(24));
  AcceptLicense.SetBounds(0, ScaleY(208), Width - ScaleX(143), ScaleY(24));
  LicenseButton.SetBounds(Width - ScaleX(132), ScaleY(205), ScaleX(132), ScaleY(29));
end;

procedure InitializeWizard;
begin
  InstallerRussian := ActiveLanguage = 'russian';
  if WizardSilent then
    Exit;

  WizardForm.PageNameLabel.Font.Size := 18;
  WizardForm.PageNameLabel.Font.Style := [fsBold];
  WizardForm.PageNameLabel.AutoSize := False;
  WizardForm.PageDescriptionLabel.AutoSize := False;
  WizardForm.WizardSmallBitmapImage.AutoSize := False;
  WizardForm.WizardSmallBitmapImage.Stretch := True;
  WizardForm.WizardSmallBitmapImage.Center := True;

  RussianButton := TNewButton.Create(WizardForm);
  RussianButton.Parent := WizardForm.MainPanel;
  RussianButton.Caption := 'RU';
  RussianButton.OnClick := @ChooseInstallerLanguage;
  EnglishButton := TNewButton.Create(WizardForm);
  EnglishButton.Parent := WizardForm.MainPanel;
  EnglishButton.Caption := 'EN';
  EnglishButton.OnClick := @ChooseInstallerLanguage;

  WizardForm.SelectDirLabel.Hide;
  WizardForm.SelectDirBrowseLabel.Hide;
  WizardForm.SelectDirBitmapImage.Hide;
  WizardForm.DiskSpaceLabel.Hide;
  DirectionTitle := SetupLabel(WizardForm.SelectDirPage, 24, True);
  DirectionHint := SetupLabel(WizardForm.SelectDirPage, 10, False);
  DirectionHint.WordWrap := True;
  FolderTitle := SetupLabel(WizardForm.SelectDirPage, 10, True);

  DesktopShortcut := TNewCheckBox.Create(WizardForm);
  DesktopShortcut.Parent := WizardForm.SelectDirPage;
  DesktopShortcut.Checked := WizardIsTaskSelected('desktopicon');
  AcceptLicense := TNewCheckBox.Create(WizardForm);
  AcceptLicense.Parent := WizardForm.SelectDirPage;
  AcceptLicense.OnClick := @SetupFieldChanged;
  LicenseButton := TNewButton.Create(WizardForm);
  LicenseButton.Parent := WizardForm.SelectDirPage;
  LicenseButton.OnClick := @ViewInstallerDocument;
  InstallInfoButton := TNewButton.Create(WizardForm);
  InstallInfoButton.Parent := WizardForm;
  InstallInfoButton.OnClick := @ViewInstallerDocument;
  WizardForm.DirEdit.OnChange := @SetupFieldChanged;

  InstallPercent := SetupLabel(WizardForm.InstallingPage, 18, True);
  InstallPercent.Caption := '0%';
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := not WizardSilent and ((PageID = wpLicense) or (PageID = wpInfoBefore) or (PageID = wpSelectTasks));
end;

function NextButtonClick(PageID: Integer): Boolean;
begin
  Result := True;
  if not WizardSilent and (PageID = wpSelectDir) then
  begin
    Result := AcceptLicense.Checked and (Trim(WizardForm.DirEdit.Text) <> '');
    if not Result then
      Exit;
    if DesktopShortcut.Checked then
      WizardSelectTasks('desktopicon')
    else
      WizardSelectTasks('');
  end;
end;

procedure CurPageChanged(PageID: Integer);
var
  HeaderWidth, PageWidth: Integer;
begin
  if WizardSilent then
    Exit;

  HeaderWidth := WizardForm.MainPanel.ClientWidth;
  WizardForm.WizardSmallBitmapImage.SetBounds(ScaleX(24), ScaleY(11), ScaleX(44), ScaleY(44));
  WizardForm.PageNameLabel.SetBounds(ScaleX(83), ScaleY(6), HeaderWidth - ScaleX(220), ScaleY(33));
  WizardForm.PageDescriptionLabel.SetBounds(ScaleX(85), ScaleY(39), HeaderWidth - ScaleX(220), ScaleY(19));
  RussianButton.SetBounds(HeaderWidth - ScaleX(118), ScaleY(18), ScaleX(42), ScaleY(27));
  EnglishButton.SetBounds(HeaderWidth - ScaleX(70), ScaleY(18), ScaleX(42), ScaleY(27));
  WizardForm.NextButton.SetBounds(WizardForm.ClientWidth - ScaleX(147),
    WizardForm.ClientHeight - ScaleY(39), ScaleX(128), ScaleY(28));
  WizardForm.CancelButton.SetBounds(WizardForm.ClientWidth - ScaleX(259),
    WizardForm.ClientHeight - ScaleY(39), ScaleX(102), ScaleY(28));
  InstallInfoButton.SetBounds(ScaleX(24), WizardForm.ClientHeight - ScaleY(39), ScaleX(122), ScaleY(28));
  InstallInfoButton.Visible := PageID = wpSelectDir;
  if PageID = wpSelectDir then
    LayoutDirectionPage
  else if PageID = wpInstalling then
  begin
    PageWidth := WizardForm.InstallingPage.ClientWidth;
    WizardForm.StatusLabel.SetBounds(0, ScaleY(29), PageWidth, ScaleY(25));
    WizardForm.ProgressGauge.SetBounds(0, ScaleY(65), PageWidth, ScaleY(18));
    WizardForm.FilenameLabel.SetBounds(0, ScaleY(137), PageWidth, ScaleY(40));
    InstallPercent.SetBounds(0, ScaleY(95), PageWidth, ScaleY(40));
  end
  else if PageID = wpFinished then
  begin
    WizardForm.WizardBitmapImage2.Hide;
    WizardForm.FinishedHeadingLabel.Font.Size := 24;
    WizardForm.FinishedHeadingLabel.SetBounds(ScaleX(30), ScaleY(28), WizardForm.ClientWidth - ScaleX(60), ScaleY(58));
    WizardForm.FinishedLabel.SetBounds(ScaleX(32), ScaleY(105), WizardForm.ClientWidth - ScaleX(64), ScaleY(60));
  end;
  ApplyInstallerText;
end;

procedure UpdateInstallerProgress(Current, Maximum: Integer);
begin
  if not WizardSilent and (Maximum > 0) then
    InstallPercent.Caption := IntToStr(Round(100.0 * Current / Maximum)) + '%';
end;
