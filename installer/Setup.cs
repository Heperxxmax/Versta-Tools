using Microsoft.Win32;
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Threading;
using System.Threading.Tasks;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Markup;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using Path = System.IO.Path;

[assembly: AssemblyTitle("Versta App Setup")]
[assembly: AssemblyProduct("Versta App")]

class Setup
{
    static readonly Assembly Assembly = typeof(Setup).Assembly;
    static readonly string[] Programs = { "versta-app", "versta-terminal", "versta-sftp", "versta" };
    readonly Window window;
    readonly TextBox folder;
    readonly CheckBox links;
    readonly Button action;
    readonly Button browse;
    readonly Button language;
    readonly Button cancel;
    readonly TextBlock error;
    readonly bool updating;
    bool switchingLanguage;
    bool russian = true;
    bool busy;
    bool installed;

    [STAThread]
    static void Main()
    {
        bool first;
        using (var mutex = new Mutex(true, @"Local\VerstaAppSetup", out first))
        {
            if (!first) return;
            var app = new Application();
            app.Run(new Setup().window);
        }
    }

    T Find<T>(string name) where T : FrameworkElement
    {
        return (T)window.FindName(name);
    }

    string Text(string ru, string en) { return russian ? ru : en; }

    public Setup()
    {
        using (var stream = Assembly.GetManifestResourceStream("Window.xaml"))
            window = (Window)XamlReader.Load(stream);
        window.FontFamily = new FontFamily(new Uri("pack://application:,,,/"),
            "./Fonts/#Onest, Segoe UI");
        folder = Find<TextBox>("Folder");
        links = Find<CheckBox>("Links");
        action = Find<Button>("Action");
        browse = Find<Button>("Browse");
        language = Find<Button>("Language");
        cancel = Find<Button>("Cancel");
        error = Find<TextBlock>("Error");

        string previous = Registry.GetValue(
            @"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall\Versta App",
            "InstallLocation", null) as string;
        previous = (previous ?? "").Trim('"');
        updating = Path.IsPathRooted(previous) && File.Exists(Path.Combine(previous, "uninstall.exe"));
        folder.Text = updating ? previous :
            Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Versta App");
        browse.IsEnabled = !updating;
        folder.ToolTip = folder.Text;
        Find<TextBlock>("Version").Text = "Windows x64";
        language.Click += async delegate { await SwitchLanguage(); };
        browse.Click += delegate { ChooseFolder(); };
        action.Click += async delegate { await PerformAction(); };
        cancel.Click += delegate { window.Close(); };
        Find<Button>("Close").Click += delegate { window.Close(); };
        window.Closing += (sender, args) => args.Cancel = busy;
        window.PreviewKeyDown += (sender, args) => {
            if (args.Key != System.Windows.Input.Key.Escape || busy) return;
            args.Handled = true;
            window.Close();
        };
        Find<Grid>("Sky").MouseLeftButtonDown += delegate { window.DragMove(); };
        Refresh();
        window.Loaded += delegate {
            DrawSky();
            Reveal(Find<Grid>("Sky"), 4, 420);
            Reveal(Find<StackPanel>("Brand"), 12, 380, 65);
            Reveal(Find<StackPanel>("Stage"), 12, 350, 110);
            Reveal(Find<Border>("Footer"), 6, 300, 180);
            AnimateCheckmark(true);
        };
        links.Checked += delegate { AnimateCheckmark(true); };
        links.Unchecked += delegate { AnimateCheckmark(false); };
        foreach (var button in new[] { action, browse, language, cancel, Find<Button>("Close") })
            AnimateButton(button);
    }

    void AnimateCheckmark(bool show)
    {
        if (!SystemParameters.ClientAreaAnimation) return;
        links.ApplyTemplate();
        var tick = (Shape)links.Template.FindName("Tick", links);
        var fill = (Border)links.Template.FindName("CheckFill", links);
        tick.BeginAnimation(Shape.StrokeDashOffsetProperty, Ease(show ? 11 : 0, show ? 0 : 11, 220));
        tick.BeginAnimation(UIElement.OpacityProperty, Ease(show ? 0 : 1, show ? 1 : 0, 220));
        fill.BeginAnimation(UIElement.OpacityProperty, show ? Ease(0, 1, 150) : Ease(1, 0, 160, 90));
    }

    async Task SwitchLanguage()
    {
        if (switchingLanguage) return;
        var surfaces = new UIElement[] { Find<StackPanel>("Stage"), Find<Border>("Footer"), language };
        bool animate = SystemParameters.ClientAreaAnimation;
        switchingLanguage = true;
        try
        {
            if (animate)
            {
                foreach (var surface in surfaces)
                    surface.BeginAnimation(UIElement.OpacityProperty,
                        new DoubleAnimation(0, TimeSpan.FromMilliseconds(95)));
                await Task.Delay(100);
                if (!window.IsLoaded) return;
            }
            russian = !russian;
            error.Text = "";
            Refresh();
            if (animate)
                foreach (var surface in surfaces)
                    surface.BeginAnimation(UIElement.OpacityProperty, Ease(0, 1, 210));
        }
        finally { switchingLanguage = false; }
    }

    static AnimationTimeline Ease(double from, double to, int duration, int delay = 0)
    {
        var easing = new CubicEase { EasingMode = EasingMode.EaseOut };
        if (delay > 0)
        {
            var delayed = new DoubleAnimationUsingKeyFrames { FillBehavior = FillBehavior.Stop };
            delayed.KeyFrames.Add(new DiscreteDoubleKeyFrame(from, KeyTime.FromTimeSpan(TimeSpan.Zero)));
            delayed.KeyFrames.Add(new DiscreteDoubleKeyFrame(from, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(delay))));
            delayed.KeyFrames.Add(new EasingDoubleKeyFrame(to, KeyTime.FromTimeSpan(TimeSpan.FromMilliseconds(delay + duration)), easing));
            return delayed;
        }
        return new DoubleAnimation(from, to, TimeSpan.FromMilliseconds(duration)) {
            EasingFunction = easing,
            FillBehavior = FillBehavior.Stop
        };
    }

    static void Reveal(UIElement element, double offset, int duration, int delay = 0)
    {
        if (!SystemParameters.ClientAreaAnimation) return;
        var slide = new TranslateTransform();
        element.RenderTransform = slide;
        slide.BeginAnimation(TranslateTransform.YProperty, Ease(offset, 0, duration, delay));
        element.BeginAnimation(UIElement.OpacityProperty, Ease(0, 1, duration, delay));
    }

    static void AnimateButton(Button button)
    {
        if (!SystemParameters.ClientAreaAnimation) return;
        var scale = new ScaleTransform();
        button.RenderTransformOrigin = new Point(.5, .5);
        button.RenderTransform = scale;
        Action<double> animate = value => {
            var motion = new DoubleAnimation(value, TimeSpan.FromMilliseconds(140)) {
                EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut }
            };
            scale.BeginAnimation(ScaleTransform.ScaleXProperty, motion);
            scale.BeginAnimation(ScaleTransform.ScaleYProperty, motion);
        };
        button.MouseEnter += delegate { animate(1.025); };
        button.MouseLeave += delegate { animate(1); };
        button.PreviewMouseLeftButtonDown += delegate { animate(.97); };
        button.PreviewMouseLeftButtonUp += delegate { animate(1.025); };
        button.IsEnabledChanged += delegate { animate(1); };
    }

    void DrawSky()
    {
        var random = new Random(41);
        var stars = Find<Canvas>("Stars");
        for (int i = 0; i < 80; i++)
        {
            double size = random.NextDouble() * 1.6 + .6;
            var star = new Ellipse { Width = size, Height = size, Fill = Brushes.White,
                Opacity = random.NextDouble() * .6 + .2 };
            Canvas.SetLeft(star, random.Next(598));
            Canvas.SetTop(star, random.Next(115));
            stars.Children.Add(star);
        }
        if (!SystemParameters.ClientAreaAnimation) return;
        var rise = new DoubleAnimation(154, 87, TimeSpan.FromSeconds(.95));
        rise.EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut };
        Find<Ellipse>("Sun").BeginAnimation(Canvas.TopProperty, rise);
        stars.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(0, 1, TimeSpan.FromSeconds(1)));
    }

    void Refresh()
    {
        language.Content = russian ? "EN" : "RU";
        language.IsEnabled = !busy;
        Find<Button>("Close").IsEnabled = !busy;
        Find<StackPanel>("Options").Visibility = busy || installed ? Visibility.Collapsed : Visibility.Visible;
        Find<Border>("Progress").Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
        Find<Border>("Result").Visibility = installed ? Visibility.Visible : Visibility.Collapsed;
        Find<TextBlock>("Destination").Text = folder.Text;
        Find<TextBlock>("Destination").ToolTip = folder.Text;
        action.IsEnabled = !busy;
        cancel.IsEnabled = !busy;
        cancel.Content = installed ? Text("Готово", "Done") : Text("Отмена", "Cancel");
        browse.Content = Text("Обзор", "Browse");
        links.Content = Text("Создать ярлыки на рабочем столе и в меню «Пуск»",
                             "Create desktop and Start menu shortcuts");
        Find<TextBlock>("Location").Text = Text("Папка установки", "Install location");
        var heading = Find<TextBlock>("Heading");
        var description = Find<TextBlock>("Description");
        if (installed)
        {
            heading.Text = Text("Versta App готова к работе", "Versta App is ready");
            description.Text = Text("Откройте Versta App и выберите Terminal или SFTP.",
                                    "Open Versta App and choose Terminal or SFTP.");
            action.Content = Text("Запустить", "Launch");
        }
        else if (busy)
        {
            heading.Text = Text("Устанавливаем Versta App", "Installing Versta App");
            description.Text = Text("Распаковываем файлы и настраиваем приложения.",
                                    "Unpacking files and setting up your apps.");
            action.Content = Text("Установка…", "Installing…");
        }
        else
        {
            heading.Text = updating ? Text("Обновление Versta App", "Update Versta App")
                                    : Text("Установка Versta App", "Install Versta App");
            description.Text = Text("В комплект входят лаунчер, Terminal и SFTP.",
                                    "Includes the launcher, Terminal and SFTP.");
            action.Content = updating ? Text("Обновить", "Update") : Text("Установить", "Install");
        }
    }

    void ChooseFolder()
    {
        if (switchingLanguage) return;
        try
        {
            string initial = Directory.Exists(folder.Text) ? folder.Text : Path.GetDirectoryName(folder.Text);
            string path = FolderPicker.Show(window, initial,
                Text("???????? ????? ?????????", "Choose install location"),
                Text("??????? ?????", "Select folder"));
            if (path == null) return;
            folder.Text = String.Equals(Path.GetFileName(path), "Versta App", StringComparison.OrdinalIgnoreCase)
                ? path : Path.Combine(path, "Versta App");
            folder.ToolTip = folder.Text;
            error.Text = "";
            Reveal(Find<StackPanel>("Stage"), 4, 180);
        }
        catch (Exception ex) { error.Text = ex.Message; }
    }

    async Task PerformAction()
    {
        if (busy || switchingLanguage) return;
        error.Text = "";
        string destination = folder.Text;
        if (installed)
        {
            try
            {
                Process.Start(new ProcessStartInfo(Path.Combine(destination, "versta-app.exe"))
                    { WorkingDirectory = destination });
                window.Close();
            }
            catch (Exception ex) { error.Text = ex.Message; }
            return;
        }
        busy = true;
        Refresh();
        Reveal(Find<StackPanel>("Stage"), 8, 280);
        var sweep = Find<Rectangle>("ProgressSweep");
        Canvas.SetLeft(sweep, 0);
        if (SystemParameters.ClientAreaAnimation)
        {
            sweep.BeginAnimation(Canvas.LeftProperty, new DoubleAnimation(-140, 524, TimeSpan.FromMilliseconds(1150)) {
                RepeatBehavior = RepeatBehavior.Forever
            });
        }
        bool shortcuts = links.IsChecked == true;
        try
        {
            await Task.Run(() => Install(destination, shortcuts));
            installed = true;
        }
        catch (Exception ex) { error.Text = ex.Message; }
        finally {
            sweep.BeginAnimation(Canvas.LeftProperty, null);
            busy = false;
            Refresh();
            Reveal(Find<StackPanel>("Stage"), 8, 250);
            if (installed)
            {
                Reveal(Find<Border>("Result"), 8, 300, 65);
                if (SystemParameters.ClientAreaAnimation)
                    Find<System.Windows.Shapes.Path>("SuccessTick").BeginAnimation(
                        Shape.StrokeDashOffsetProperty, Ease(12, 0, 350, 110));
            }
        }
    }

    void Install(string destination, bool shortcuts)
    {
        if (destination.Length > 220 || destination.StartsWith(@"\\") || destination.Contains("\""))
            throw new IOException(Text("Выберите более короткий путь на локальном диске.",
                                       "Choose a shorter path on a local drive."));
        if (!updating && Directory.Exists(destination) && Directory.GetFileSystemEntries(destination).Length > 0)
            throw new IOException(Text("Папка уже содержит файлы. Выберите пустую папку.",
                                        "This folder contains files. Choose an empty folder."));
        foreach (string name in Programs)
        {
            foreach (var process in Process.GetProcessesByName(name))
            using (process)
            {
                if (String.Equals(process.MainModule.FileName,
                        Path.Combine(destination, name + ".exe"), StringComparison.OrdinalIgnoreCase))
                    throw new IOException(Text("Закройте " + name + " и повторите установку.",
                                               "Close " + name + " and try again."));
            }
        }
        string package = Path.Combine(Path.GetTempPath(), "Versta-" + Guid.NewGuid() + ".exe");
        try
        {
            using (var source = Assembly.GetManifestResourceStream("package.exe"))
            using (var output = new FileStream(package, FileMode.CreateNew, FileAccess.Write))
                source.CopyTo(output);
            // NSIS requires the unquoted destination to be the final argument.
            string args = (shortcuts ? "/S" : "/S /NS") + " /D=" + destination;
            using (var child = Process.Start(new ProcessStartInfo(package, args) { UseShellExecute = false }))
            {
                child.WaitForExit();
                if (child.ExitCode != 0)
                    throw new IOException(Text("Ошибка установки. Код ", "Installation failed. Code ") + child.ExitCode);
            }
            foreach (string name in Programs)
                if (!File.Exists(Path.Combine(destination, name + ".exe")))
                    throw new IOException(Text("Не найден файл ", "Missing file ") + name + ".exe");
        }
        finally
        {
            try { File.Delete(package); }
            catch (IOException) { }
        }
    }
}
