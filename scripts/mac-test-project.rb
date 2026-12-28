require 'xcodeproj'
abort unless ENV['GNSSCOPE_TEST_HOST'] == 'github-hosted' && ENV['GITHUB_REF'] == 'refs/heads/qa/089-macos-picker'
project = Xcodeproj::Project.new('Dialogs.xcodeproj')
target = project.new_target(:ui_test_bundle, 'Panels', :osx, '14.0')
target.add_file_references([project.main_group.new_file('scripts/Panels.swift')])
target.build_configurations.each do |cfg|
  cfg.build_settings.merge!('PRODUCT_BUNDLE_IDENTIFIER' => 'org.gnsscope.probe.panels',
    'SWIFT_VERSION' => '5.0', 'GENERATE_INFOPLIST_FILE' => 'YES', 'CODE_SIGN_IDENTITY' => '-',
    'CODE_SIGN_STYLE' => 'Manual', 'ENABLE_APP_SANDBOX' => 'NO')
end
project.save
scheme = Xcodeproj::XCScheme.new
scheme.add_build_target(target)
scheme.add_test_target(target)
scheme.save_as(project.path, 'Panels', true)
